/** 账目付款 / 承担明细的行类型与金额、比例换算工具 */

/** 付款明细行：金额、分类、付款人（null = 未付款）、付款日期 */
export interface PaymentRow {
  amount: number | null
  categoryId: string | null
  memberId: string | null
  paidAt: string | null
}

/** 承担明细行：金额、比例、承担人 */
export interface BearerRow {
  amount: number | null
  percent: number | null
  memberId: string
}

/**
 * 账目表单预填（AI 草稿卡片等场景）：
 * 分类可为空（未匹配现有分类时由用户在表单中选择），承担明细按金额给出。
 */
export interface BillPreset {
  title: string
  amount: number
  date: string
  categoryId: string | null
  payerMemberId: string | null
  paymentAmount: number
  paidAt: string | null
  bearers: Array<{ memberId: string; amount: number }>
  note: string
}

export interface PercentRow {
  percent: number | null
}

export interface AmountRow {
  amount: number | null
}

export function sumPercentCents(rows: PercentRow[]): number {
  return rows.reduce((sum, row) => sum + Math.round((row.percent ?? 0) * 100), 0)
}

export function sumAmountCents(rows: AmountRow[]): number {
  return rows.reduce(
    (sum, row) => sum + (row.amount == null ? 0 : Math.round(row.amount * 100)),
    0,
  )
}

export function splitEvenlyPercents(count: number): number[] {
  if (count <= 0) return []
  const base = Math.floor(10000 / count)
  const remainder = 10000 - base * count
  return Array.from(
    { length: count },
    (_, index) => (base + (index < remainder ? 1 : 0)) / 100,
  )
}

/** 将任意正比例归一化为合计 100.00%（0.01% 精度，最大余数法） */
export function normalizeRows<T extends PercentRow>(rows: T[]): T[] {
  if (rows.length === 0) return []
  const weights = rows.map((row) => Math.max(0, row.percent ?? 0))
  const total = weights.reduce((sum, weight) => sum + weight, 0)
  if (total <= 0) {
    const even = splitEvenlyPercents(rows.length)
    return rows.map((row, index) => ({ ...row, percent: even[index] ?? null }))
  }
  const raw = weights.map((weight) => (weight / total) * 10000)
  const floors = raw.map((value) => Math.floor(value + 1e-9))
  const remainder = 10000 - floors.reduce((sum, value) => sum + value, 0)
  const order = raw
    .map((value, index) => ({ index, frac: value - (floors[index] ?? 0) }))
    .sort((a, b) => b.frac - a.frac || a.index - b.index)
  const bp = [...floors]
  for (let i = 0; i < remainder; i += 1) {
    const target = order[i % order.length]
    if (target) bp[target.index] = (bp[target.index] ?? 0) + 1
  }
  return rows.map((row, index) => ({
    ...row,
    percent: (bp[index] ?? 0) / 100,
  }))
}

export function percentToAmount(
  total: number | null,
  percent: number | null,
): number | null {
  if (total == null || percent == null) return null
  return Math.round(total * percent) / 100
}

/** 按比例重算各行金额，并把最后一行调整为余额，保证金额合计精确等于账目总额 */
export function applyPercentsToAmounts<T extends PercentRow>(
  rows: T[],
  total: number | null,
): Array<T & { amount: number | null }> {
  const result = rows.map((row) => ({
    ...row,
    amount: percentToAmount(total, row.percent),
  }))
  if (total == null) return result
  const totalCents = Math.round(total * 100)
  const withPercent = result
    .map((row, index) => ({ row, index }))
    .filter((item) => item.row.percent != null)
  if (withPercent.length > 0) {
    const last = withPercent[withPercent.length - 1]!
    const othersCents = withPercent
      .slice(0, -1)
      .reduce((sum, item) => sum + Math.round((item.row.amount ?? 0) * 100), 0)
    last.row.amount = Math.max(0, totalCents - othersCents) / 100
  }
  return result
}

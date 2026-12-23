/** 按权重把金额（分）分摊到各项，采用最大余数法保证合计精确等于 totalCents */
export function allocateCents(totalCents: number, weights: number[]): number[] {
  if (weights.length === 0) return []
  let totalWeight = weights.reduce((sum, w) => sum + Math.max(0, w), 0)
  let normalized = weights.map((w) => Math.max(0, w))
  if (totalWeight <= 0) {
    normalized = weights.map(() => 1)
    totalWeight = normalized.length
  }
  const result = normalized.map((w) => {
    const exact = (totalCents * w) / totalWeight
    return Math.floor(exact + 1e-9)
  })
  const allocated = result.reduce((sum, v) => sum + v, 0)
  const order = normalized
    .map((w, index) => {
      const exact = (totalCents * w) / totalWeight
      return { index, frac: exact - Math.floor(exact + 1e-9) }
    })
    .sort((a, b) => b.frac - a.frac || a.index - b.index)
  let leftover = totalCents - allocated
  let cursor = 0
  while (leftover > 0 && order.length > 0) {
    const target = order[cursor % order.length]!.index
    result[target] = (result[target] ?? 0) + 1
    leftover -= 1
    cursor += 1
  }
  if (leftover < 0) {
    // 极端情况下浮点误差导致多分，按顺序扣回
    let over = -leftover
    let idx = 0
    while (over > 0 && idx < result.length) {
      if (result[idx]! > 0) {
        result[idx]! -= 1
        over -= 1
      }
      idx += 1
    }
  }
  return result
}

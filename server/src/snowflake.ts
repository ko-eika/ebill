/**
 * 雪花算法 ID（十进制字符串，63 位非负整数，URL / 文件名安全）。
 *
 * 结构（高位到低位）：
 *   1 bit 符号位（固定 0）
 *   41 bit 毫秒时间戳（相对 EPOCH = 2020-01-01T00:00:00Z，可用约 69 年）
 *   10 bit 机器号（0..1023，由 SNOWFLAKE_WORKER_ID 配置）
 *   12 bit 毫秒内序列号（0..4095，每毫秒最多 4096 个 ID）
 */

export const SNOWFLAKE_EPOCH = Date.UTC(2020, 0, 1)
const WORKER_BITS = 10n
const SEQUENCE_BITS = 12n
const MAX_WORKER_ID = (1n << WORKER_BITS) - 1n
const MAX_SEQUENCE = (1n << SEQUENCE_BITS) - 1n

export interface SnowflakeGenerator {
  nextId(): string
  readonly workerId: number
}

function parseWorkerId(value: string | undefined): number {
  if (value === undefined || value.trim() === '') return 0
  const num = Number(value)
  if (!Number.isInteger(num) || num < 0 || num > Number(MAX_WORKER_ID)) {
    throw new Error(`SNOWFLAKE_WORKER_ID 必须是 0..${MAX_WORKER_ID} 的整数`)
  }
  return num
}

export function newSnowflakeGenerator(workerId = 0, now: () => number = Date.now): SnowflakeGenerator {
  if (!Number.isInteger(workerId) || BigInt(workerId) < 0 || BigInt(workerId) > MAX_WORKER_ID) {
    throw new Error(`workerId 必须是 0..${MAX_WORKER_ID} 的整数`)
  }
  const worker = BigInt(workerId)
  let lastTimestamp = -1n
  let sequence = 0n

  return {
    workerId,
    nextId(): string {
      let timestamp = BigInt(now())
      if (timestamp < SNOWFLAKE_EPOCH) {
        throw new Error('系统时间早于雪花纪元，无法生成 ID')
      }
      if (timestamp < lastTimestamp) {
        // 时钟回拨：等待追平（最多 2 秒，避免长时间挂起）
        const limit = lastTimestamp + 2000n
        while (timestamp < lastTimestamp) {
          timestamp = BigInt(now())
          if (timestamp > limit) {
            throw new Error('检测到系统时钟回拨，拒绝生成重复 ID')
          }
        }
      }
      if (timestamp === lastTimestamp) {
        sequence = (sequence + 1n) & MAX_SEQUENCE
        if (sequence === 0n) {
          while (timestamp <= lastTimestamp) {
            timestamp = BigInt(now())
          }
        }
      } else {
        sequence = 0n
      }
      lastTimestamp = timestamp
      const id =
        ((timestamp - BigInt(SNOWFLAKE_EPOCH)) << (WORKER_BITS + SEQUENCE_BITS)) |
        (worker << SEQUENCE_BITS) |
        sequence
      return id.toString()
    },
  }
}

export const defaultGenerator = newSnowflakeGenerator(parseWorkerId(process.env.SNOWFLAKE_WORKER_ID))

export function nextId(): string {
  return defaultGenerator.nextId()
}

/** 校验是否为合法的雪花 ID（十进制字符串且在 63 位范围内） */
export function isSnowflakeId(value: string): boolean {
  if (!/^\d{1,19}$/.test(value)) return false
  const num = BigInt(value)
  return num >= 0n && num < (1n << 63n)
}

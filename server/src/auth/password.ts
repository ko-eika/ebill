import { randomBytes, scrypt, timingSafeEqual } from 'node:crypto'

const KEY_LENGTH = 64

function scryptAsync(password: string, salt: Buffer, keyLength: number): Promise<Buffer> {
  return new Promise((resolve, reject) => {
    scrypt(password, salt, keyLength, (error, key) => {
      if (error) {
        reject(error)
        return
      }
      resolve(key)
    })
  })
}

/**
 * 生成格式为 scrypt$<salt>$<hash> 的密码摘要。
 */
export async function hashPassword(password: string): Promise<string> {
  const salt = randomBytes(16)
  const derivedKey = await scryptAsync(password, salt, KEY_LENGTH)
  return `scrypt$${salt.toString('base64url')}$${derivedKey.toString('base64url')}`
}

export async function verifyPassword(password: string, stored: string): Promise<boolean> {
  const [scheme, saltPart, hashPart] = stored.split('$')
  if (scheme !== 'scrypt' || !saltPart || !hashPart) {
    return false
  }

  const salt = Buffer.from(saltPart, 'base64url')
  const expected = Buffer.from(hashPart, 'base64url')
  const derivedKey = await scryptAsync(password, salt, expected.length)

  if (derivedKey.length !== expected.length) {
    return false
  }
  return timingSafeEqual(derivedKey, expected)
}

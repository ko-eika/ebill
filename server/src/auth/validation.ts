import { z } from 'zod'

export const usernameSchema = z
  .string()
  .trim()
  .min(2, '用户名至少 2 个字符')
  .max(32, '用户名最多 32 个字符')
  .regex(/^[\p{L}\p{N}_-]+$/u, '用户名只能包含字母、数字、下划线或短横线')

export const passwordSchema = z
  .string()
  .min(8, '密码至少 8 位')
  .max(72, '密码最多 72 位')

export const roleSchema = z.enum(['admin', 'user'])

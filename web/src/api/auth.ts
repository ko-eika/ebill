import { http } from './http'

export type UserRole = 'admin' | 'user'

export interface AuthUser {
  id: string
  username: string
  displayName: string
  role: UserRole
  isActive: boolean
  createdAt: string
}

export interface SetupStatus {
  initialized: boolean
}

/** 登录 / 初始化 / 当前用户接口的响应：`csrfToken` 与当前会话绑定，写请求通过 `X-CSRF-Token` 携带 */
export interface AuthSession {
  user: AuthUser
  csrfToken: string
}

interface ChangePasswordResponse {
  ok: boolean
  csrfToken: string
}

export async function fetchAuthStatus(): Promise<SetupStatus> {
  const { data } = await http.get<SetupStatus>('/auth/status')
  return data
}

export async function setupAccount(input: {
  username: string
  displayName?: string
  password: string
}): Promise<AuthSession> {
  const { data } = await http.post<AuthSession>('/auth/setup', input)
  return data
}

export async function login(input: {
  username: string
  password: string
}): Promise<AuthSession> {
  const { data } = await http.post<AuthSession>('/auth/login', input)
  return data
}

export async function logout(): Promise<void> {
  await http.post('/auth/logout')
}

export async function fetchMe(): Promise<AuthSession> {
  const { data } = await http.get<AuthSession>('/auth/me')
  return data
}

export async function updateProfile(input: {
  displayName: string
}): Promise<AuthUser> {
  const { data } = await http.patch<{ user: AuthUser }>('/auth/me', input)
  return data.user
}

export async function changePassword(input: {
  currentPassword: string
  newPassword: string
}): Promise<string> {
  const { data } = await http.post<ChangePasswordResponse>('/auth/change-password', input)
  return data.csrfToken
}

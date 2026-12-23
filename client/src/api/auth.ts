import { http } from './http'

export type UserRole = 'admin' | 'user'

export interface AuthUser {
  id: number
  username: string
  displayName: string
  role: UserRole
  isActive: boolean
  createdAt: string
}

export interface SetupStatus {
  initialized: boolean
}

interface UserResponse {
  user: AuthUser
}

export async function fetchAuthStatus(): Promise<SetupStatus> {
  const { data } = await http.get<SetupStatus>('/auth/status')
  return data
}

export async function setupAccount(input: {
  username: string
  displayName?: string
  password: string
}): Promise<AuthUser> {
  const { data } = await http.post<UserResponse>('/auth/setup', input)
  return data.user
}

export async function login(input: {
  username: string
  password: string
}): Promise<AuthUser> {
  const { data } = await http.post<UserResponse>('/auth/login', input)
  return data.user
}

export async function logout(): Promise<void> {
  await http.post('/auth/logout')
}

export async function fetchMe(): Promise<AuthUser> {
  const { data } = await http.get<UserResponse>('/auth/me')
  return data.user
}

export async function updateProfile(input: {
  displayName: string
}): Promise<AuthUser> {
  const { data } = await http.patch<UserResponse>('/auth/me', input)
  return data.user
}

export async function changePassword(input: {
  currentPassword: string
  newPassword: string
}): Promise<void> {
  await http.post('/auth/change-password', input)
}

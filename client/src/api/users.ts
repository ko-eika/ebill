import { http } from './http'
import type { AuthUser, UserRole } from './auth'

export type ManagedUser = AuthUser

export async function fetchUsers(): Promise<ManagedUser[]> {
  const { data } = await http.get<{ users: ManagedUser[] }>('/users')
  return data.users
}

export async function createUser(input: {
  username: string
  displayName?: string
  password: string
  role: UserRole
}): Promise<ManagedUser> {
  const { data } = await http.post<{ user: ManagedUser }>('/users', input)
  return data.user
}

export async function updateUser(
  id: number,
  input: { displayName?: string; role?: UserRole; isActive?: boolean },
): Promise<ManagedUser> {
  const { data } = await http.patch<{ user: ManagedUser }>(
    `/users/${id}`,
    input,
  )
  return data.user
}

export async function resetUserPassword(
  id: number,
  password: string,
): Promise<void> {
  await http.post(`/users/${id}/reset-password`, { password })
}

export async function deleteUser(id: number): Promise<void> {
  await http.delete(`/users/${id}`)
}

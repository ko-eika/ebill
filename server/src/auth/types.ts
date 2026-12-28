export type UserRole = 'admin' | 'user'

export interface UserRow {
  id: string
  username: string
  display_name: string
  password_hash: string
  role: UserRole
  is_active: number
  created_at: number
}

export interface PublicUser {
  id: string
  username: string
  displayName: string
  role: UserRole
  isActive: boolean
  createdAt: string
}

export function toPublicUser(row: UserRow): PublicUser {
  return {
    id: row.id,
    username: row.username,
    displayName: row.display_name,
    role: row.role,
    isActive: row.is_active === 1,
    createdAt: new Date(row.created_at).toISOString(),
  }
}

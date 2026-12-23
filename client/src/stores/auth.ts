import { computed, ref } from 'vue'
import { defineStore } from 'pinia'
import {
  changePassword as changePasswordApi,
  fetchMe,
  login as loginApi,
  logout as logoutApi,
  setupAccount,
  updateProfile as updateProfileApi,
  type AuthUser,
} from '@/api/auth'

export const useAuthStore = defineStore('auth', () => {
  const user = ref<AuthUser | null>(null)
  const initialized = ref(false)
  const submitting = ref(false)

  const isAuthenticated = computed(() => user.value !== null)
  const isAdmin = computed(() => user.value?.role === 'admin')
  const displayName = computed(() => user.value?.displayName ?? '')

  async function ensureInitialized(): Promise<void> {
    if (initialized.value) {
      return
    }

    try {
      user.value = await fetchMe()
    } catch {
      user.value = null
    } finally {
      initialized.value = true
    }
  }

  async function login(username: string, password: string): Promise<void> {
    submitting.value = true
    try {
      user.value = await loginApi({ username, password })
      initialized.value = true
    } finally {
      submitting.value = false
    }
  }

  async function setup(input: {
    username: string
    displayName?: string
    password: string
  }): Promise<void> {
    submitting.value = true
    try {
      user.value = await setupAccount(input)
      initialized.value = true
    } finally {
      submitting.value = false
    }
  }

  async function logout(): Promise<void> {
    try {
      await logoutApi()
    } finally {
      user.value = null
    }
  }

  /** 修改自己的昵称（个人信息） */
  async function updateProfile(displayName: string): Promise<void> {
    user.value = await updateProfileApi({ displayName })
  }

  /** 修改自己的密码（服务端会注销其他会话并给当前客户端换发新会话） */
  async function changePassword(
    currentPassword: string,
    newPassword: string,
  ): Promise<void> {
    await changePasswordApi({ currentPassword, newPassword })
  }

  return {
    user,
    initialized,
    submitting,
    isAuthenticated,
    isAdmin,
    displayName,
    ensureInitialized,
    login,
    setup,
    logout,
    updateProfile,
    changePassword,
  }
})

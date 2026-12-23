import { computed, ref, watch } from 'vue'
import { defineStore } from 'pinia'
import { i18n } from '@/i18n'
import { getApiErrorMessage } from '@/api/http'
import * as ledgerApi from '@/api/ledgers'
import { useAuthStore } from '@/stores/auth'
import {
  memberByUserId,
  type BillAttachment,
  type DirectoryUser,
  type Ledger,
  type LedgerMember,
  type LedgerPermission,
} from '@/mock/ledgers'

/**
 * 账本 Store（真实后端 API）
 *
 * 列表经 GET /api/ledgers 加载；所有增删改调用对应接口，接口返回完整账本后
 * 直接替换本地缓存（upsertLedger），组件通过 store 响应式数据更新。
 * 写操作失败时抛出错误，由调用方展示提示。
 */

export interface LedgerInput {
  name: string
  description: string
  color?: string
}

export interface MemberInput {
  name: string
  /** 绑定的系统用户 id（null / 省略 = 仅账本成员，不绑定账号） */
  userId?: number | null
  permission: LedgerPermission
}

export interface CategoryInput {
  name: string
  color: string
  icon: string
  parentId: string | null
}

export interface BillInput {
  title: string
  amount: number
  date: string
  paymentDetails: Array<{
    categoryId: string
    memberId: string | null
    amount: number
    paidAt: string | null
  }>
  bearerDetails: Array<{
    memberId: string
    amount: number
  }>
  note: string
  attachments: BillAttachment[]
}

export interface SettlementInput {
  fromMemberId: string
  toMemberId: string
  amount: number
  date: string
  note: string
  attachments: BillAttachment[]
}

export const useLedgerStore = defineStore('ledgers', () => {
  const auth = useAuthStore()
  const ledgers = ref<Ledger[]>([])
  const loaded = ref(false)
  const loading = ref(false)
  const loadError = ref('')
  const directory = ref<DirectoryUser[]>([])

  let loadPromise: Promise<void> | null = null
  let loadedUserId: number | null = null
  let directoryPromise: Promise<DirectoryUser[]> | null = null

  /** 账号切换 / 退出登录时清空缓存 */
  watch(
    () => auth.user?.id,
    (userId) => {
      if (userId !== loadedUserId) {
        ledgers.value = []
        loaded.value = false
        loading.value = false
        loadError.value = ''
        loadPromise = null
        loadedUserId = null
      }
      if (userId == null) {
        directory.value = []
        directoryPromise = null
      }
    },
  )

  /** 当前用户可访问的账本：绑定的成员账本；系统管理员可访问全部账本 */
  const myLedgers = computed(() => {
    if (auth.isAdmin) return ledgers.value
    const userId = auth.user?.id
    if (userId == null) return []
    return ledgers.value.filter((ledger) =>
      ledger.members.some((m) => m.userId === userId),
    )
  })

  function getLedger(ledgerId: string): Ledger | undefined {
    return myLedgers.value.find((ledger) => ledger.id === ledgerId)
  }

  /** 当前用户在该账本中的成员记录（未绑定/非成员则为 undefined） */
  function myMemberOf(ledger: Ledger | undefined): LedgerMember | undefined {
    return ledger ? memberByUserId(ledger, auth.user?.id) : undefined
  }

  function upsertLedger(ledger: Ledger): void {
    const index = ledgers.value.findIndex((item) => item.id === ledger.id)
    if (index >= 0) {
      ledgers.value.splice(index, 1, ledger)
    } else {
      ledgers.value.push(ledger)
    }
  }

  /** 首次进入 / 刷新后加载当前用户的账本 */
  async function ensureInitialized(): Promise<void> {
    const userId = auth.user?.id
    if (userId == null) return
    if (loaded.value && loadedUserId === userId) return
    if (loadPromise) return loadPromise

    loading.value = true
    loadError.value = ''
    loadPromise = (async () => {
      try {
        const list = await ledgerApi.fetchLedgers()
        if (auth.user?.id !== userId) return
        ledgers.value = list
        loaded.value = true
        loadedUserId = userId
      } catch (error) {
        loadError.value = getApiErrorMessage(error, i18n.global.t('ledgers.errLoad'))
      } finally {
        loading.value = false
        loadPromise = null
      }
    })()
    return loadPromise
  }

  async function reload(): Promise<void> {
    loaded.value = false
    loadedUserId = null
    await ensureInitialized()
  }

  /** 可绑定为账本成员的用户目录（登录后可用，缓存一次） */
  async function ensureDirectory(): Promise<DirectoryUser[]> {
    if (directory.value.length > 0) return directory.value
    if (!directoryPromise) {
      directoryPromise = ledgerApi
        .fetchDirectory()
        .then((list) => {
          directory.value = list
          return list
        })
        .catch((error) => {
          directoryPromise = null
          throw error
        })
    }
    return directoryPromise
  }

  // ---------- 账本 ----------

  async function createLedger(input: LedgerInput): Promise<Ledger> {
    const t = i18n.global.t
    const ledger = await ledgerApi.createLedger({
      name: input.name.trim(),
      description: input.description.trim(),
      color: input.color,
      defaultCategories: [
        { name: t('ledgers.defaultCategories.food'), color: '#f97316' },
        { name: t('ledgers.defaultCategories.transport'), color: '#3b82f6' },
        { name: t('ledgers.defaultCategories.shopping'), color: '#ec4899' },
        { name: t('ledgers.defaultCategories.other'), color: '#64748b' },
      ],
    })
    upsertLedger(ledger)
    return ledger
  }

  async function updateLedger(ledgerId: string, input: LedgerInput): Promise<Ledger> {
    const ledger = await ledgerApi.updateLedger(ledgerId, {
      name: input.name.trim(),
      description: input.description.trim(),
      color: input.color,
    })
    upsertLedger(ledger)
    return ledger
  }

  async function deleteLedger(ledgerId: string): Promise<void> {
    await ledgerApi.deleteLedger(ledgerId)
    ledgers.value = ledgers.value.filter((ledger) => ledger.id !== ledgerId)
  }

  // ---------- 成员 ----------

  async function addMember(ledgerId: string, input: MemberInput): Promise<Ledger> {
    const ledger = await ledgerApi.addMember(ledgerId, {
      name: input.name.trim(),
      userId: input.userId ?? null,
      permission: input.permission,
    })
    upsertLedger(ledger)
    return ledger
  }

  async function updateMember(
    ledgerId: string,
    memberId: string,
    input: MemberInput,
  ): Promise<Ledger> {
    const ledger = await ledgerApi.updateMember(ledgerId, memberId, {
      name: input.name.trim(),
      userId: input.userId ?? null,
      permission: input.permission,
    })
    upsertLedger(ledger)
    return ledger
  }

  async function removeMember(ledgerId: string, memberId: string): Promise<Ledger> {
    const ledger = await ledgerApi.removeMember(ledgerId, memberId)
    upsertLedger(ledger)
    return ledger
  }

  async function transferOwnership(
    ledgerId: string,
    targetUser: DirectoryUser,
  ): Promise<Ledger> {
    const ledger = await ledgerApi.transferOwnership(ledgerId, targetUser.id)
    upsertLedger(ledger)
    return ledger
  }

  // ---------- 分类（多级） ----------

  async function addCategory(ledgerId: string, input: CategoryInput): Promise<Ledger> {
    const ledger = await ledgerApi.addCategory(ledgerId, {
      name: input.name.trim(),
      color: input.color,
      icon: input.icon,
      parentId: input.parentId,
    })
    upsertLedger(ledger)
    return ledger
  }

  async function updateCategory(
    ledgerId: string,
    categoryId: string,
    input: CategoryInput,
  ): Promise<Ledger> {
    const ledger = await ledgerApi.updateCategory(ledgerId, categoryId, {
      name: input.name.trim(),
      color: input.color,
      icon: input.icon,
      parentId: input.parentId,
    })
    upsertLedger(ledger)
    return ledger
  }

  async function deleteCategory(ledgerId: string, categoryId: string): Promise<Ledger> {
    const ledger = await ledgerApi.deleteCategory(ledgerId, categoryId)
    upsertLedger(ledger)
    return ledger
  }

  // ---------- 账目 ----------

  async function addBill(ledgerId: string, input: BillInput): Promise<Ledger> {
    const ledger = await ledgerApi.addBill(ledgerId, {
      title: input.title.trim(),
      amount: input.amount,
      date: input.date,
      paymentDetails: input.paymentDetails.map((d) => ({ ...d })),
      bearerDetails: input.bearerDetails.map((d) => ({ ...d })),
      note: input.note.trim(),
      attachments: input.attachments,
    })
    upsertLedger(ledger)
    return ledger
  }

  async function updateBill(
    ledgerId: string,
    billId: string,
    input: BillInput,
  ): Promise<Ledger> {
    const ledger = await ledgerApi.updateBill(ledgerId, billId, {
      title: input.title.trim(),
      amount: input.amount,
      date: input.date,
      paymentDetails: input.paymentDetails.map((d) => ({ ...d })),
      bearerDetails: input.bearerDetails.map((d) => ({ ...d })),
      note: input.note.trim(),
      attachments: input.attachments,
    })
    upsertLedger(ledger)
    return ledger
  }

  async function deleteBill(ledgerId: string, billId: string): Promise<Ledger> {
    const ledger = await ledgerApi.deleteBill(ledgerId, billId)
    upsertLedger(ledger)
    return ledger
  }

  // ---------- 转账记录（结算） ----------

  async function addSettlement(
    ledgerId: string,
    input: SettlementInput,
  ): Promise<Ledger> {
    const ledger = await ledgerApi.addSettlement(ledgerId, {
      fromMemberId: input.fromMemberId,
      toMemberId: input.toMemberId,
      amount: input.amount,
      date: input.date,
      note: input.note.trim(),
      attachments: input.attachments,
    })
    upsertLedger(ledger)
    return ledger
  }

  async function updateSettlement(
    ledgerId: string,
    settlementId: string,
    input: SettlementInput,
  ): Promise<Ledger> {
    const ledger = await ledgerApi.updateSettlement(ledgerId, settlementId, {
      fromMemberId: input.fromMemberId,
      toMemberId: input.toMemberId,
      amount: input.amount,
      date: input.date,
      note: input.note.trim(),
      attachments: input.attachments,
    })
    upsertLedger(ledger)
    return ledger
  }

  async function deleteSettlement(
    ledgerId: string,
    settlementId: string,
  ): Promise<Ledger> {
    const ledger = await ledgerApi.deleteSettlement(ledgerId, settlementId)
    upsertLedger(ledger)
    return ledger
  }

  return {
    ledgers,
    loaded,
    loading,
    loadError,
    directory,
    myLedgers,
    ensureInitialized,
    reload,
    ensureDirectory,
    getLedger,
    myMemberOf,
    createLedger,
    updateLedger,
    deleteLedger,
    addMember,
    updateMember,
    removeMember,
    transferOwnership,
    addCategory,
    updateCategory,
    deleteCategory,
    addBill,
    updateBill,
    deleteBill,
    addSettlement,
    updateSettlement,
    deleteSettlement,
  }
})

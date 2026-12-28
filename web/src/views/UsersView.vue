<script setup lang="ts">
import { computed, h, onBeforeUnmount, onMounted, ref } from 'vue'
import { useI18n } from 'vue-i18n'
import { useRouter } from 'vue-router'
// 组件由 NaiveUiResolver 按需自动引入；hooks / 类型 / 渲染函数里用到的组件需手动导入
import {
  NAvatar,
  NButton,
  NDropdown,
  NSpace,
  NTag,
  useDialog,
  useMessage,
  type DataTableColumns,
  type DropdownOption,
} from 'naive-ui'
import { getApiErrorMessage } from '@/api/http'
import {
  deleteUser,
  fetchUsers,
  updateUser,
  type ManagedUser,
} from '@/api/users'
import { useAppStore } from '@/stores/app'
import { useAuthStore } from '@/stores/auth'
import { PlusIcon } from '@/components/icons'
import ResetPasswordModal from '@/components/users/ResetPasswordModal.vue'
import UserFormModal from '@/components/users/UserFormModal.vue'

const { t } = useI18n()
const app = useAppStore()
const auth = useAuthStore()
const router = useRouter()
const message = useMessage()
const dialog = useDialog()

const users = ref<ManagedUser[]>([])
const loading = ref(false)
const errorMessage = ref('')
const isMobile = ref(false)
let mobileQuery: MediaQueryList | null = null

function handleMobileChange(event?: MediaQueryListEvent) {
  isMobile.value = event ? event.matches : (mobileQuery?.matches ?? false)
}

const showForm = ref(false)
const editing = ref<ManagedUser | null>(null)
const showReset = ref(false)
const resetting = ref<ManagedUser | null>(null)

const activeAdminCount = computed(
  () => users.value.filter((user) => user.role === 'admin' && user.isActive).length,
)
const editingIsSelf = computed(
  () => editing.value !== null && editing.value.id === auth.user?.id,
)

function roleLabel(role: ManagedUser['role']): string {
  return role === 'admin' ? t('users.roleAdmin') : t('users.roleUser')
}

function roleTagType(
  role: ManagedUser['role'],
): 'warning' | 'default' {
  return role === 'admin' ? 'warning' : 'default'
}

function formatDate(value: string): string {
  return new Intl.DateTimeFormat(app.locale, {
    year: 'numeric',
    month: '2-digit',
    day: '2-digit',
  }).format(new Date(value))
}

const rowKey = (row: ManagedUser) => row.id

function roleTag(role: ManagedUser['role']) {
  return h(
    NTag,
    { type: roleTagType(role), size: 'small', round: true },
    () => roleLabel(role),
  )
}

function statusTag(isActive: boolean) {
  return h(
    NTag,
    { type: isActive ? 'success' : 'error', size: 'small', round: true },
    () => (isActive ? t('users.statusActive') : t('users.statusDisabled')),
  )
}

function mobileActions(user: ManagedUser): DropdownOption[] {
  const options: DropdownOption[] = [
    { label: t('users.edit'), key: 'edit' },
    { label: t('users.resetPassword'), key: 'reset' },
  ]
  if (user.id !== auth.user?.id) {
    options.push(
      { type: 'divider', key: 'divider2' },
      {
        label: user.isActive ? t('users.actionDisable') : t('users.actionEnable'),
        key: 'toggle',
      },
      { label: t('users.actionDelete'), key: 'delete' },
    )
  }
  return options
}

function onMobileAction(user: ManagedUser, key: string | number) {
  if (key === 'edit') openEdit(user)
  else if (key === 'reset') openReset(user)
  else void handleAction(user, key)
}

const columns = computed<DataTableColumns<ManagedUser>>(() => {
  const userCell = (row: ManagedUser) =>
    h('div', { class: 'user-cell' }, [
      h(NAvatar, { round: true, size: isMobile.value ? 32 : 36 }, () =>
        row.displayName.slice(0, 1).toUpperCase(),
      ),
      h('div', { class: 'user-meta' }, [
        h('strong', [
          row.displayName,
          row.id === auth.user?.id
            ? h(
                NTag,
                { size: 'small', round: true, bordered: false, type: 'info' },
                () => t('users.selfBadge'),
              )
            : null,
        ]),
        h('span', `@${row.username}`),
        isMobile.value
          ? h('div', { class: 'user-mobile-tags' }, [
              roleTag(row.role),
              statusTag(row.isActive),
            ])
          : null,
      ]),
    ])

  if (isMobile.value) {
    return [
      {
        title: t('users.colUser'),
        key: 'user',
        render: userCell,
      },
      {
        title: t('users.colActions'),
        key: 'actions',
        align: 'right',
        width: 76,
        render: (row) =>
          h(
            NDropdown,
            {
              trigger: 'click',
              options: mobileActions(row),
              onSelect: (key: string | number) => onMobileAction(row, key),
            },
            {
              default: () =>
                h(
                  NButton,
                  { size: 'small', quaternary: true },
                  () => t('users.more'),
                ),
            },
          ),
      },
    ]
  }

  return [
    {
      title: t('users.colUser'),
      key: 'user',
      minWidth: 220,
      render: userCell,
    },
    {
      title: t('users.colRole'),
      key: 'role',
      width: 120,
      render: (row) => roleTag(row.role),
    },
    {
      title: t('users.colStatus'),
      key: 'isActive',
      width: 100,
      render: (row) => statusTag(row.isActive),
    },
    {
      title: t('users.colCreatedAt'),
      key: 'createdAt',
      width: 140,
      render: (row) =>
        h('span', { class: 'muted' }, formatDate(row.createdAt)),
    },
    {
      title: t('users.colActions'),
      key: 'actions',
      align: 'right',
      render: (row) =>
        h(NSpace, { justify: 'end', size: 2, wrap: true }, () => [
          h(
            NButton,
            { size: 'tiny', quaternary: true, onClick: () => openEdit(row) },
            () => t('users.edit'),
          ),
          h(
            NButton,
            { size: 'tiny', quaternary: true, onClick: () => openReset(row) },
            () => t('users.resetPassword'),
          ),
          row.id !== auth.user?.id
            ? h(
                NDropdown,
                {
                  trigger: 'click',
                  options: userActions(row),
                  onSelect: (key: string | number) => void handleAction(row, key),
                },
                {
                  default: () =>
                    h(
                      NButton,
                      { size: 'tiny', quaternary: true },
                      () => t('users.more'),
                    ),
                },
              )
            : h(
                NTag,
                { size: 'small', bordered: false },
                () => t('users.currentAccount'),
              ),
        ]),
    },
  ]
})

async function loadUsers() {
  loading.value = true
  errorMessage.value = ''
  try {
    users.value = await fetchUsers()
  } catch (error) {
    errorMessage.value = getApiErrorMessage(error, t('users.errLoad'))
  } finally {
    loading.value = false
  }
}

function openCreate() {
  editing.value = null
  showForm.value = true
}

function openEdit(user: ManagedUser) {
  editing.value = user
  showForm.value = true
}

function openReset(user: ManagedUser) {
  resetting.value = user
  showReset.value = true
}

function userActions(user: ManagedUser): DropdownOption[] {
  return [
    {
      label: user.isActive ? t('users.actionDisable') : t('users.actionEnable'),
      key: 'toggle',
    },
    { type: 'divider', key: 'divider' },
    {
      label: t('users.actionDelete'),
      key: 'delete',
    },
  ]
}

async function toggleActive(user: ManagedUser) {
  try {
    await updateUser(user.id, { isActive: !user.isActive })
    message.success(user.isActive ? t('users.msgDisabled') : t('users.msgEnabled'))
    await loadUsers()
  } catch (error) {
    message.error(getApiErrorMessage(error, t('users.errUpdate')))
  }
}

function confirmDelete(user: ManagedUser) {
  dialog.warning({
    title: t('users.confirmDeleteTitle'),
    content: t('users.confirmDelete', { name: user.displayName }),
    positiveText: t('users.actionDelete'),
    negativeText: t('common.cancel'),
    onPositiveClick: async () => {
      try {
        await deleteUser(user.id)
        message.success(t('users.msgDeleted'))
        await loadUsers()
      } catch (error) {
        message.error(getApiErrorMessage(error, t('users.errDelete')))
      }
    },
  })
}

async function handleAction(user: ManagedUser, key: string | number) {
  if (key === 'toggle') {
    await toggleActive(user)
    return
  }
  if (key === 'delete') {
    confirmDelete(user)
  }
}

async function handleResetSaved() {
  const resetSelf = resetting.value?.id === auth.user?.id
  resetting.value = null
  await loadUsers()

  if (resetSelf) {
    await auth.logout()
    message.success(t('users.msgResetSelf'))
    await router.replace({ name: 'login' })
    return
  }

  message.success(t('users.msgResetOther'))
}

onMounted(() => {
  mobileQuery = window.matchMedia('(max-width: 640px)')
  handleMobileChange()
  mobileQuery.addEventListener('change', handleMobileChange)
  void loadUsers()
})

onBeforeUnmount(() => {
  mobileQuery?.removeEventListener('change', handleMobileChange)
})
</script>

<template>
  <n-el class="users-page">
    <n-el tag="header" class="page-head">
      <n-el>
        <n-el tag="h2">{{ t('users.title') }}</n-el>
        <n-el tag="p">{{ t('users.summary', { n: users.length, a: activeAdminCount }) }}</n-el>
      </n-el>
      <n-button type="primary" @click="openCreate">
        <template #icon><PlusIcon :size="16" /></template>
        {{ t('users.create') }}
      </n-button>
    </n-el>

    <n-alert v-if="errorMessage" type="error" :bordered="false">
      <n-flex justify="space-between" align="center">
        <n-el tag="span">{{ errorMessage }}</n-el>
        <n-button text type="error" @click="loadUsers">{{
          t('common.retry')
        }}</n-button>
      </n-flex>
    </n-alert>

    <n-card :bordered="true" content-style="padding: 0" class="table-card">
      <n-data-table
        :columns="columns"
        :data="users"
        :loading="loading"
        :bordered="false"
        :single-line="true"
        :pagination="false"
        :row-key="rowKey"
      >
        <template #empty>
          <n-empty :description="t('users.empty')" />
        </template>
      </n-data-table>
    </n-card>

    <UserFormModal
      v-model:show="showForm"
      :user="editing"
      :is-self="editingIsSelf"
      @saved="loadUsers"
    />

    <ResetPasswordModal
      v-model:show="showReset"
      :user="resetting"
      @saved="handleResetSaved"
    />
  </n-el>
</template>

<style scoped>
.users-page {
  display: grid;
  gap: 16px;
  width: 100%;
}

.page-head {
  display: flex;
  flex-wrap: wrap;
  align-items: flex-end;
  justify-content: space-between;
  gap: 16px;
}

.page-head h2 {
  margin: 0;
  font-size: 20px;
  letter-spacing: -0.01em;
}

.page-head p {
  margin: 6px 0 0;
  color: var(--eb-text-secondary);
  font-size: 13px;
}

.table-card {
  border-radius: 14px;
  overflow: hidden;
}

/* 表格单元格由渲染函数生成（NDataTable 内），需用 :deep 命中 scoped 样式 */
:deep(.user-cell) {
  display: flex;
  align-items: center;
  gap: 12px;
  min-width: 0;
}

:deep(.user-meta) {
  display: flex;
  flex-direction: column;
  min-width: 0;
}

:deep(.user-meta strong) {
  display: flex;
  align-items: center;
  gap: 6px;
  overflow: hidden;
  font-size: 14px;
  text-overflow: ellipsis;
  white-space: nowrap;
}

:deep(.user-meta > span) {
  overflow: hidden;
  color: var(--eb-text-tertiary);
  font-size: 12px;
  text-overflow: ellipsis;
  white-space: nowrap;
}

:deep(.user-mobile-tags) {
  display: flex;
  flex-wrap: wrap;
  gap: 4px;
  margin-top: 3px;
}

:deep(.muted) {
  color: var(--eb-text-secondary);
  font-size: 13px;
}
</style>

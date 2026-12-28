<script setup lang="ts">
import { computed, ref } from 'vue'
import { useI18n } from 'vue-i18n'
import { useDialog, useMessage } from 'naive-ui'
import MemberFormModal from './MemberFormModal.vue'
import TransferOwnershipModal from './TransferOwnershipModal.vue'
import { PlusIcon } from '@/components/icons'
import {
  permissionsFor,
  type Ledger,
  type LedgerMember,
} from '@/mock/ledgers'
import { getApiErrorMessage } from '@/api/http'
import { useAuthStore } from '@/stores/auth'
import { useLedgerStore } from '@/stores/ledgers'

const props = defineProps<{
  show: boolean
  ledger: Ledger
}>()

const emit = defineEmits<{
  'update:show': [value: boolean]
}>()

const { t } = useI18n()
const auth = useAuthStore()
const store = useLedgerStore()
const dialog = useDialog()
const message = useMessage()

const permissions = computed(() =>
  permissionsFor(props.ledger, auth.user?.id, auth.isAdmin),
)

const showForm = ref(false)
const editing = ref<LedgerMember | null>(null)
const showTransfer = ref(false)

function letter(name: string): string {
  return name.trim().slice(0, 1).toUpperCase()
}

function isMe(member: LedgerMember): boolean {
  return member.userId != null && member.userId === auth.user?.id
}

/** 权限标签：所有（所有者）/ 管理 / 读写 / 只读 */
function permissionLabel(member: LedgerMember): string {
  if (member.role === 'owner') return t('members.permOwner')
  if (member.permission === 'read') return t('members.permRead')
  if (member.permission === 'admin') return t('members.permAdmin')
  return t('members.permWrite')
}

function memberTagType(member: LedgerMember): 'info' | 'default' {
  if (member.role === 'owner') return 'info'
  return member.permission === 'read' ? 'default' : 'info'
}

function formatJoined(ts: number): string {
  return new Intl.DateTimeFormat(useI18n().locale.value, {
    year: 'numeric',
    month: '2-digit',
    day: '2-digit',
  }).format(new Date(ts))
}

function openAdd() {
  editing.value = null
  showForm.value = true
}

function openEdit(member: LedgerMember) {
  editing.value = member
  showForm.value = true
}

function confirmRemove(member: LedgerMember) {
  dialog.warning({
    title: t('members.confirmRemoveTitle'),
    content: t('members.confirmRemove', { name: member.name }),
    positiveText: t('members.remove'),
    negativeText: t('common.cancel'),
    onPositiveClick: async () => {
      try {
        await store.removeMember(props.ledger.id, member.id)
        message.success(t('members.msgRemoved'))
      } catch (error) {
        message.error(getApiErrorMessage(error, t('common.errRequest')))
      }
    },
  })
}
</script>

<template>
  <n-drawer
    :show="show"
    placement="right"
    :width="'min(460px, 100vw)'"
    @update:show="emit('update:show', $event)"
  >
    <n-drawer-content :title="t('members.title')" closable>
      <n-el class="members-panel">
        <n-el class="panel-head">
          <n-text depth="3" class="hint">{{ t('members.subtitle') }}</n-text>
          <n-text v-if="!permissions.canManageMembers" depth="3" class="hint">
            {{ t('members.ownerOnlyHint') }}
          </n-text>
        </n-el>

        <n-list class="member-list" :show-divider="false">
          <n-list-item
            v-for="member in ledger.members"
            :key="member.id"
            class="member-card"
          >
            <template #prefix>
              <n-avatar round :size="38" class="avatar">
                {{ letter(member.name) }}
              </n-avatar>
            </template>

            <n-el class="member-main">
              <n-flex align="center" :size="6" wrap>
                <n-text strong>{{ member.name }}</n-text>
                <n-tag
                  size="small"
                  round
                  :bordered="false"
                  :type="memberTagType(member)"
                >
                  {{ permissionLabel(member) }}
                </n-tag>
                <n-tag v-if="isMe(member)" size="small" round :bordered="false">
                  {{ t('members.you') }}
                </n-tag>
              </n-flex>
              <n-text depth="3" class="member-sub">
                <template v-if="member.userId != null && member.username">
                  @{{ member.username }}
                </template>
                <template v-else>{{ t('members.unbound') }}</template>
                ·
                {{ t('members.joinedAt', { date: formatJoined(member.joinedAt) }) }}
              </n-text>
            </n-el>

            <template #suffix>
              <n-el v-if="permissions.canManageMembers" class="row-actions">
                <template v-if="member.role === 'owner'">
                  <n-button quaternary size="tiny" @click="openEdit(member)">
                    {{ t('common.edit') }}
                  </n-button>
                  <n-button
                    v-if="permissions.canTransferOwnership"
                    quaternary
                    size="tiny"
                    @click="showTransfer = true"
                  >
                    {{ t('members.transferOwnership') }}
                  </n-button>
                </template>
                <template v-else>
                  <n-button quaternary size="tiny" @click="openEdit(member)">
                    {{ t('common.edit') }}
                  </n-button>
                  <n-button
                    quaternary
                    size="tiny"
                    type="error"
                    @click="confirmRemove(member)"
                  >
                    {{ t('members.remove') }}
                  </n-button>
                </template>
              </n-el>
            </template>
          </n-list-item>

          <!-- 列表内占位：添加成员 -->
          <n-list-item
            v-if="permissions.canManageMembers"
            class="member-add-card"
            role="button"
            tabindex="0"
            :aria-label="t('members.add')"
            @click="openAdd"
            @keydown.enter="openAdd"
          >
            <template #prefix>
              <n-el class="member-add-icon"><PlusIcon :size="18" /></n-el>
            </template>
            <n-el class="member-add-text">
              <n-el tag="strong" class="member-add-title">
                {{ t('members.add') }}
              </n-el>
              <n-el tag="span" class="member-add-hint">
                {{ t('members.addHint') }}
              </n-el>
            </n-el>
          </n-list-item>
        </n-list>
      </n-el>

      <MemberFormModal
        v-model:show="showForm"
        :ledger="ledger"
        :member="editing"
      />
      <TransferOwnershipModal v-model:show="showTransfer" :ledger="ledger" />
    </n-drawer-content>
  </n-drawer>
</template>

<style scoped>
.members-panel {
  display: grid;
  gap: 14px;
}

.panel-head {
  display: grid;
  gap: 10px;
}

.hint {
  margin: 0;
  font-size: 12px;
  line-height: 1.6;
}

.member-list {
  display: grid;
  gap: 10px;
  background: transparent;
}

.member-list :deep(.n-list-item) {
  padding: 12px 14px;
  border: 1px solid var(--eb-border);
  border-radius: 14px;
  background: var(--eb-surface);
}

.member-list :deep(.n-list-item__prefix) {
  margin-right: 12px;
}

.member-list :deep(.n-list-item__suffix) {
  margin-left: 12px;
}

.member-list :deep(.n-list-item.member-add-card) {
  border-style: dashed;
  background: color-mix(in srgb, var(--eb-surface) 72%, transparent);
  cursor: pointer;
  transition:
    border-color 0.15s ease,
    background 0.15s ease;
}

.member-list :deep(.n-list-item.member-add-card:hover),
.member-list :deep(.n-list-item.member-add-card:focus-visible) {
  border-color: color-mix(in srgb, var(--eb-primary) 45%, var(--eb-border));
  background: color-mix(in srgb, var(--eb-primary) 5%, var(--eb-surface));
  outline: none;
}

.member-add-icon {
  display: grid;
  place-items: center;
  width: 34px;
  height: 34px;
  border: 1px dashed color-mix(in srgb, var(--eb-primary) 40%, var(--eb-border));
  border-radius: 10px;
  background: var(--eb-primary-soft);
  color: var(--eb-primary-soft-text);
  flex-shrink: 0;
}

.member-add-text {
  display: flex;
  flex-direction: column;
  gap: 2px;
  min-width: 0;
}

.member-add-title {
  color: var(--eb-text);
  font-size: 14px;
  font-weight: 600;
}

.member-add-hint {
  color: var(--eb-text-tertiary);
  font-size: 12px;
}

.avatar {
  background-color: var(--eb-primary-soft);
  color: var(--eb-primary-soft-text);
  font-size: 15px;
  font-weight: 600;
  flex-shrink: 0;
}

.member-main {
  flex: 1;
  min-width: 0;
  display: flex;
  flex-direction: column;
  gap: 2px;
}

.member-sub {
  font-size: 12px;
}
</style>

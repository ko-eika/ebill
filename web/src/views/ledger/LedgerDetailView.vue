<script setup lang="ts">
import { computed, ref } from 'vue'
import { useI18n } from 'vue-i18n'
import { useRoute, useRouter } from 'vue-router'
import { NGAvatarGroup } from 'naive-ui/generic'
import MembersDrawer from '@/components/ledger/MembersDrawer.vue'
import { ChevronLeftIcon } from '@/components/icons'
import { memberByUserId, permissionsFor } from '@/mock/ledgers'
import { useAuthStore } from '@/stores/auth'
import { useLedgerStore } from '@/stores/ledgers'
import {
  memberAvatarDropdownOptions,
  memberAvatarOptions,
} from '@/utils/avatar'

const { t } = useI18n()
const route = useRoute()
const router = useRouter()
const auth = useAuthStore()
const store = useLedgerStore()

void store.ensureInitialized()

const ledgerId = computed(() => String(route.params.id ?? ''))
const ledger = computed(() => store.getLedger(ledgerId.value))
const loading = computed(
  () => store.loading || (!store.loaded && !store.loadError),
)

const showMembers = ref(false)

const myMember = computed(() =>
  ledger.value ? memberByUserId(ledger.value, auth.user?.id) : undefined,
)

const permissions = computed(() =>
  permissionsFor(ledger.value, auth.user?.id, auth.isAdmin),
)

/** 角色/权限标签：所有者不显示；系统管理员显示「系统管理员」；其他绑定成员显示其权限 */
const myPermissionLabel = computed(() => {
  const p = permissions.value
  if (p.isOwner) return ''
  if (p.isSystemAdmin) return t('members.systemAdminTag')
  const member = myMember.value
  if (!member) return ''
  if (member.permission === 'read') return t('members.permRead')
  if (member.permission === 'admin') return t('members.permAdmin')
  return t('members.permWrite')
})

const tabs = computed(() => [
  { name: 'ledger-bills', label: t('ledger.tabs.bills') },
  { name: 'ledger-settlements', label: t('ledger.tabs.settlements') },
  { name: 'ledger-categories', label: t('ledger.tabs.categories') },
  { name: 'ledger-attachments', label: t('attachments.tab') },
])

const activeTab = computed(() => String(route.name ?? 'ledger-bills'))

function switchTab(name: string) {
  if (name === route.name) return
  void router.push({ name, params: { id: ledgerId.value } })
}

function goBack() {
  void router.push({ name: 'ledgers' })
}

function letter(name: string): string {
  return name.trim().slice(0, 1).toUpperCase()
}
</script>

<template>
  <n-el class="ledger-detail">
    <n-alert v-if="store.loadError" type="error" :bordered="false">
      <n-flex justify="space-between" align="center">
        <n-el tag="span">{{ store.loadError }}</n-el>
        <n-button text type="error" @click="store.reload()">{{
          t('common.retry')
        }}</n-button>
      </n-flex>
    </n-alert>

    <n-spin v-else-if="loading" size="large" class="detail-loading" />

    <template v-else-if="ledger">
      <n-el tag="header" class="ledger-head">
        <n-button
          quaternary
          circle
          class="back-btn"
          :aria-label="t('ledgers.back')"
          @click="goBack"
        >
          <template #icon><ChevronLeftIcon :size="18" /></template>
        </n-button>

        <n-avatar
          :round="false"
          :size="44"
          class="emblem"
          :style="{ background: ledger.color }"
        >
          {{ letter(ledger.name) }}
        </n-avatar>

        <n-el class="head-main">
          <n-el class="title-line">
            <n-el tag="h2">{{ ledger.name }}</n-el>
            <n-tag
              v-if="myPermissionLabel"
              type="info"
              size="small"
              round
              :bordered="false"
              :title="t('ledger.myPermission')"
            >
              {{ myPermissionLabel }}
            </n-tag>
          </n-el>
          <n-el tag="p" class="head-meta">
            <n-el tag="span">{{ t('ledgers.memberCount', { n: ledger.members.length }) }}</n-el>
            <n-el tag="span" class="dot">·</n-el>
            <n-el tag="span">{{ t('ledgers.billCount', { n: ledger.bills.length }) }}</n-el>
            <template v-if="ledger.description">
              <n-el tag="span" class="dot">·</n-el>
              <n-el tag="span" class="head-desc">{{ ledger.description }}</n-el>
            </template>
          </n-el>
        </n-el>

        <n-button
          quaternary
          round
          class="head-members"
          :title="t('members.title')"
          @click="showMembers = true"
        >
          <n-g-avatar-group
            class="members-avatars"
            :options="memberAvatarOptions(ledger.members)"
            :max="5"
            :size="26"
            :theme-overrides="{ gap: '-7px' }"
          >
            <template #avatar="{ option }">
              <n-tooltip>
                <template #trigger>
                  <n-avatar round class="mini-avatar">{{ option.letter }}</n-avatar>
                </template>
                {{ option.name }}
              </n-tooltip>
            </template>
            <template #rest="{ options: restOptions, rest }">
              <n-el tag="span" class="members-rest" @click.stop>
                <n-dropdown
                  :options="memberAvatarDropdownOptions(restOptions)"
                  placement="top"
                >
                  <n-avatar round class="mini-avatar mini-more">+{{ rest }}</n-avatar>
                </n-dropdown>
              </n-el>
            </template>
          </n-g-avatar-group>
          <n-el tag="span" class="members-label">{{ t('ledger.members') }}</n-el>
        </n-button>
      </n-el>

      <n-tabs
        :value="activeTab"
        type="line"
        class="ledger-tabs"
        @update:value="switchTab"
      >
        <n-tab v-for="tab in tabs" :key="tab.name" :name="tab.name">
          {{ tab.label }}
        </n-tab>
      </n-tabs>

      <n-el class="ledger-tab-body">
        <router-view />
      </n-el>

      <MembersDrawer v-model:show="showMembers" :ledger="ledger" />
    </template>

    <n-result
      v-else
      status="404"
      :title="t('ledgers.notFound')"
      class="not-found"
    >
      <template #footer>
        <n-button @click="goBack">{{ t('ledgers.back') }}</n-button>
      </template>
    </n-result>
  </n-el>
</template>

<style scoped>
.ledger-detail {
  display: grid;
  gap: 14px;
  width: 100%;
}

/* 桌面端：账本详情撑满主区域高度，页头 / 标签固定，标签页内容自行滚动 */
@media (min-width: 1366px) {
  .ledger-detail {
    display: flex;
    flex-direction: column;
    height: 100%;
    min-height: 0;
  }

  .ledger-head,
  .ledger-tabs {
    flex-shrink: 0;
  }

  .ledger-tab-body {
    flex: 1;
    min-height: 0;
    display: flex;
    flex-direction: column;
  }
}

.ledger-head {
  display: flex;
  align-items: center;
  gap: 12px;
  min-width: 0;
}

.back-btn {
  flex-shrink: 0;
}

.emblem {
  border-radius: 12px;
  color: #fff;
  font-size: 19px;
  font-weight: 700;
  flex-shrink: 0;
}

.head-main {
  flex: 1;
  min-width: 0;
}

.title-line {
  display: flex;
  align-items: center;
  gap: 8px;
  min-width: 0;
}

.title-line h2 {
  margin: 0;
  overflow: hidden;
  font-size: 20px;
  font-weight: 700;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.head-meta {
  display: flex;
  align-items: center;
  flex-wrap: wrap;
  gap: 6px;
  margin: 4px 0 0;
  color: var(--eb-text-secondary);
  font-size: 12px;
}

.dot {
  color: var(--eb-text-tertiary);
}

.head-desc {
  overflow: hidden;
  max-width: 360px;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.head-members {
  flex-shrink: 0;
  font-size: 12px;
}

.head-members :deep(.n-button__content) {
  gap: 8px;
}

.members-avatars {
  flex-shrink: 0;
}

.members-rest {
  display: inline-flex;
}

.mini-avatar {
  border: 2px solid var(--eb-surface);
  background-color: var(--eb-primary-soft);
  color: var(--eb-primary-soft-text);
  font-size: 11px;
  font-weight: 600;
}

.mini-more {
  background-color: var(--eb-surface-soft);
  color: var(--eb-text-secondary);
}

.members-label {
  white-space: nowrap;
}

.ledger-tabs {
  --n-tab-gutter: 24px;
}

.not-found {
  padding: 40px 0;
}

.detail-loading {
  display: flex;
  justify-content: center;
  padding: 48px 0;
}

@media (max-width: 640px) {
  .ledger-head {
    gap: 8px;
  }

  .emblem {
    width: 38px !important;
    height: 38px !important;
    border-radius: 10px;
    font-size: 16px;
  }

  .title-line h2 {
    font-size: 18px;
  }

  .head-meta {
    flex-wrap: nowrap;
    overflow: hidden;
    white-space: nowrap;
  }

  .head-meta > span {
    flex-shrink: 0;
  }

  .head-desc {
    flex: 1;
    min-width: 0;
    max-width: none;
  }

  .head-members :deep(.members-avatars) {
    display: none;
  }

  .head-members :deep(.n-button__content) {
    gap: 0;
  }

  .ledger-tabs {
    --n-tab-gutter: 18px;
  }
}
</style>

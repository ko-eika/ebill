<script setup lang="ts">
import { computed, ref } from 'vue'
import { useI18n } from 'vue-i18n'
import { useRouter } from 'vue-router'
import { useDialog, useMessage, type DropdownOption } from 'naive-ui'
import { NGAvatarGroup } from 'naive-ui/generic'
import LedgerFormModal from '@/components/ledger/LedgerFormModal.vue'
import ImportLedgerModal from '@/components/ledger/ImportLedgerModal.vue'
import { MoreIcon, PlusIcon, UploadIcon } from '@/components/icons'
import { exportLedger } from '@/api/ledgers'
import { getApiErrorMessage } from '@/api/http'
import { permissionsFor, type Ledger } from '@/mock/ledgers'
import { useAuthStore } from '@/stores/auth'
import { useLedgerStore } from '@/stores/ledgers'
import {
  memberAvatarDropdownOptions,
  memberAvatarOptions,
} from '@/utils/avatar'
import { formatMoney } from '@/utils/format'

const { t, locale } = useI18n()
const auth = useAuthStore()
const store = useLedgerStore()
const router = useRouter()
const dialog = useDialog()
const message = useMessage()

void store.ensureInitialized()

const showForm = ref(false)
const editing = ref<Ledger | null>(null)
const showImport = ref(false)
const exportingId = ref<string | null>(null)

const ledgers = computed(() =>
  [...store.myLedgers].sort((a, b) => b.updatedAt - a.updatedAt),
)

function totalOf(ledger: Ledger): number {
  return ledger.bills.reduce((sum, bill) => sum + bill.amount, 0)
}

function myRole(ledger: Ledger): 'owner' | 'member' {
  const me = ledger.members.find((m) => m.userId === auth.user?.id)
  return me?.role ?? 'member'
}

function formatUpdated(ts: number): string {
  return new Intl.DateTimeFormat(locale.value, {
    year: 'numeric',
    month: '2-digit',
    day: '2-digit',
  }).format(new Date(ts))
}

function cardMenu(ledger: Ledger): DropdownOption[] {
  const permissions = permissionsFor(ledger, auth.user?.id)
  const options: DropdownOption[] = []
  if (permissions.canWrite) {
    options.push({ key: 'edit', label: t('ledgers.edit') })
  }
  const exporting = exportingId.value === ledger.id
  options.push({
    key: 'export',
    label: exporting ? t('ledgers.exporting') : t('ledgers.exportEbill'),
    disabled: exporting,
  })
  if (permissions.isOwner) {
    options.push({ key: 'delete', label: t('ledgers.delete') })
  }
  return options
}

async function onCardMenu(key: string, ledger: Ledger) {
  if (key === 'export') {
    if (exportingId.value === ledger.id) return
    exportingId.value = ledger.id
    const loading = message.loading(t('ledgers.exporting'), { duration: 0 })
    try {
      await exportLedger(ledger.id, ledger.name)
      loading.destroy()
      message.success(t('ledgers.exportStarted', { name: ledger.name }))
    } catch (error) {
      loading.destroy()
      message.error(getApiErrorMessage(error, t('ledgers.exportFailed')))
    } finally {
      exportingId.value = null
    }
  } else if (key === 'edit') {
    editing.value = ledger
    showForm.value = true
  } else if (key === 'delete') {
    dialog.warning({
      title: t('ledgers.confirmDeleteTitle'),
      content: t('ledgers.confirmDelete', { name: ledger.name }),
      positiveText: t('ledgers.delete'),
      negativeText: t('common.cancel'),
      onPositiveClick: async () => {
        try {
          await store.deleteLedger(ledger.id)
          message.success(t('ledgers.msgDeleted'))
        } catch (error) {
          message.error(getApiErrorMessage(error, t('ledgers.errDelete')))
        }
      },
    })
  }
}

function openCreate() {
  editing.value = null
  showForm.value = true
}

function openLedger(ledger: Ledger) {
  void router.push({ name: 'ledger-bills', params: { id: ledger.id } })
}

function onSaved(ledger: Ledger) {
  // 新建账本后直接进入账本，方便继续邀请成员 / 记账
  if (!editing.value) {
    openLedger(ledger)
  }
}
</script>

<template>
  <n-el class="ledgers-page">
    <n-el tag="header" class="page-head">
      <n-el class="head-copy">
        <n-el tag="h2">{{ t('ledgers.title') }}</n-el>
        <n-el tag="p" class="subtitle">{{ t('ledgers.subtitle') }}</n-el>
      </n-el>
      <n-button secondary @click="showImport = true">
        <template #icon><UploadIcon :size="16" /></template>
        {{ t('ledgers.importEbill') }}
      </n-button>
    </n-el>

    <n-alert v-if="store.loadError" type="error" :bordered="false">
      <n-flex justify="space-between" align="center">
        <n-el tag="span">{{ store.loadError }}</n-el>
        <n-button text type="error" @click="store.reload()">{{
          t('common.retry')
        }}</n-button>
      </n-flex>
    </n-alert>

    <n-spin :show="store.loading">
      <n-el tag="section" class="ledger-grid">
        <n-card
          v-for="ledger in ledgers"
          :key="ledger.id"
          class="ledger-book"
          hoverable
          :style="{ '--book-color': ledger.color }"
          content-style="display: flex; flex-direction: column; height: 100%; padding: 12px 14px 12px 24px;"
          role="button"
          tabindex="0"
          @click="openLedger(ledger)"
          @keydown.enter="openLedger(ledger)"
        >
          <n-el
            v-if="myRole(ledger) !== 'owner'"
            class="book-shared"
          >
            {{ t('ledgers.sharedBadge') }}
          </n-el>

          <n-el class="book-top">
            <n-el
              v-if="cardMenu(ledger).length > 0"
              class="book-menu"
              @click.stop
            >
              <n-dropdown
                trigger="click"
                placement="bottom-end"
                :options="cardMenu(ledger)"
                @select="(key: string | number) => onCardMenu(String(key), ledger)"
              >
                <n-button quaternary circle size="tiny" text-color="#ffffff">
                  <template #icon><MoreIcon :size="15" /></template>
                </n-button>
              </n-dropdown>
            </n-el>
          </n-el>

          <n-el tag="strong" class="book-title">{{ ledger.name }}</n-el>
          <n-el v-if="ledger.description" tag="p" class="book-desc">
            {{ ledger.description }}
          </n-el>

          <n-el class="book-spacer" />

          <n-el class="book-stats">
            <n-el class="book-amount-row">
              <n-el tag="span" class="book-amount-label">
                {{ t('ledgers.totalSpend') }}
              </n-el>
              <n-el tag="strong" class="book-amount">
                {{ formatMoney(totalOf(ledger)) }}
              </n-el>
            </n-el>

            <n-el class="book-divider" />

            <n-el class="book-meta">
              <n-g-avatar-group
                class="book-avatars"
                :options="memberAvatarOptions(ledger.members)"
                :max="4"
                :size="24"
                :theme-overrides="{ gap: '-6px' }"
              >
                <template #avatar="{ option }">
                  <n-tooltip>
                    <template #trigger>
                      <n-avatar round class="book-avatar">{{ option.letter }}</n-avatar>
                    </template>
                    {{ option.name }}
                  </n-tooltip>
                </template>
                <template #rest="{ options: restOptions, rest }">
                  <n-el tag="span" class="book-rest" @click.stop>
                    <n-dropdown
                      :options="memberAvatarDropdownOptions(restOptions)"
                      placement="top"
                    >
                      <n-avatar round class="book-avatar book-rest-avatar">
                        +{{ rest }}
                      </n-avatar>
                    </n-dropdown>
                  </n-el>
                </template>
              </n-g-avatar-group>
              <n-el tag="span" class="book-counts">
                {{
                  t('ledgers.countsShort', {
                    m: ledger.members.length,
                    n: ledger.bills.length,
                  })
                }}
              </n-el>
            </n-el>
          </n-el>
          <n-el tag="span" class="book-updated">
            {{
              t('ledgers.updatedAt', { date: formatUpdated(ledger.updatedAt) })
            }}
          </n-el>
        </n-card>

        <!-- 动态添加：书架上始终保留一个「新建账本」空书位 -->
        <n-card
          class="book-slot"
          hoverable
          content-style="display: flex; flex-direction: column; align-items: center; justify-content: center; gap: 10px; height: 100%; padding: 16px 14px;"
          role="button"
          tabindex="0"
          :aria-label="t('ledgers.create')"
          @click="openCreate"
          @keydown.enter="openCreate"
        >
          <n-el class="book-slot-icon"><PlusIcon :size="22" /></n-el>
          <n-el tag="strong" class="book-slot-title">
            {{ t('ledgers.create') }}
          </n-el>
          <n-el tag="span" class="book-slot-hint">
            {{ t('ledgers.emptyHint') }}
          </n-el>
        </n-card>
      </n-el>
    </n-spin>

    <LedgerFormModal v-model:show="showForm" :ledger="editing" @saved="onSaved" />
    <ImportLedgerModal v-model:show="showImport" />
  </n-el>
</template>

<style scoped>
.ledgers-page {
  display: grid;
  gap: 20px;
  width: 100%;
}

.page-head {
  display: flex;
  align-items: flex-start;
  justify-content: space-between;
  gap: 16px;
  flex-wrap: wrap;
}

.head-copy h2 {
  margin: 0;
  font-size: 22px;
  font-weight: 700;
}

.subtitle {
  margin: 6px 0 0;
  color: var(--eb-text-secondary);
  font-size: 13px;
}

.ledger-grid {
  --book-height: 256px;
  --shelf-gap: 40px;
  display: grid;
  grid-template-columns: repeat(auto-fill, minmax(196px, 1fr));
  grid-auto-rows: var(--book-height);
  column-gap: 20px;
  row-gap: var(--shelf-gap);
  /* 给最后一行留出搁板与投影的绘制空间 */
  padding-bottom: 34px;
  /* 每行底部画一块搁板：顶沿高光 → 板身 → 底沿 → 投影 */
  background-image: linear-gradient(
    to bottom,
    transparent 0,
    transparent calc(var(--book-height) - 1px),
    var(--eb-shelf-top) calc(var(--book-height) - 1px),
    var(--eb-shelf-top) calc(var(--book-height) + 2px),
    var(--eb-shelf-body) calc(var(--book-height) + 2px),
    var(--eb-shelf-body) calc(var(--book-height) + 11px),
    var(--eb-shelf-edge) calc(var(--book-height) + 11px),
    var(--eb-shelf-edge) calc(var(--book-height) + 15px),
    var(--eb-shelf-shadow) calc(var(--book-height) + 15px),
    transparent calc(var(--book-height) + 32px)
  );
  background-size: 100% calc(var(--book-height) + var(--shelf-gap));
  background-repeat: repeat-y;
}

.ledger-book,
.book-slot {
  position: relative;
  align-self: end;
  justify-self: center;
  width: min(100%, 216px);
  height: 100%;
  max-height: var(--book-height);
  border-radius: 6px 14px 14px 6px;
  cursor: pointer;
  transition:
    transform 0.18s ease,
    box-shadow 0.18s ease,
    border-color 0.18s ease,
    background-color 0.18s ease;
}

/* 账本 = 立着的书：书脊在左，封面用账本标识色 */
.ledger-book {
  overflow: hidden;
  border: none;
  color: #fff;
  background:
    linear-gradient(120deg, rgb(255 255 255 / 8%), transparent 45%),
    linear-gradient(
      155deg,
      color-mix(in srgb, var(--book-color) 80%, black) 0%,
      color-mix(in srgb, var(--book-color) 72%, black) 52%,
      color-mix(in srgb, var(--book-color) 60%, black) 100%
    );
  box-shadow:
    0 10px 20px rgb(15 23 42 / 18%),
    0 2px 6px rgb(15 23 42 / 12%);
}

.ledger-book::before {
  content: '';
  position: absolute;
  inset: 0 auto 0 0;
  width: 12px;
  background: linear-gradient(
    90deg,
    rgb(0 0 0 / 34%) 0%,
    rgb(0 0 0 / 10%) 55%,
    rgb(255 255 255 / 16%) 72%,
    rgb(0 0 0 / 10%) 100%
  );
  pointer-events: none;
}

.ledger-book:hover,
.ledger-book:focus-visible {
  transform: translateY(-6px);
  box-shadow:
    0 18px 30px rgb(15 23 42 / 26%),
    0 4px 10px rgb(15 23 42 / 16%);
  outline: none;
}

.ledger-book:focus-visible {
  outline: 2px solid var(--eb-primary);
  outline-offset: 3px;
}

.book-shared {
  position: absolute;
  top: 12px;
  left: -32px;
  z-index: 2;
  width: 96px;
  padding: 2px 0;
  background: linear-gradient(90deg, #fde68a, #f59e0b);
  box-shadow: 0 2px 6px rgb(0 0 0 / 26%);
  color: #4a2b05;
  font-size: 11px;
  font-weight: 700;
  letter-spacing: 0.12em;
  line-height: 1.4;
  text-align: center;
  transform: rotate(-45deg);
  pointer-events: none;
}

.book-top {
  display: flex;
  align-items: center;
  justify-content: flex-end;
  gap: 6px;
  min-height: 20px;
}

.book-menu {
  display: inline-flex;
  margin: -2px -4px 0 0;
}

.book-title {
  margin-top: 6px;
  overflow: hidden;
  font-size: 17px;
  font-weight: 700;
  line-height: 1.3;
  letter-spacing: 0.01em;
  text-shadow: 0 1px 2px rgb(0 0 0 / 18%);
  display: -webkit-box;
  -webkit-line-clamp: 2;
  -webkit-box-orient: vertical;
  word-break: break-word;
}

.book-desc {
  margin: 4px 0 0;
  overflow: hidden;
  color: rgb(255 255 255 / 88%);
  font-size: 12px;
  line-height: 1.42;
  display: -webkit-box;
  -webkit-line-clamp: 2;
  -webkit-box-orient: vertical;
}

.book-spacer {
  flex: 1;
  min-height: 6px;
}

.book-stats {
  display: grid;
  gap: 10px;
  padding-top: 10px;
  border-top: 1px solid rgb(255 255 255 / 20%);
}

.book-amount-row {
  display: flex;
  flex-direction: column;
  gap: 3px;
  min-width: 0;
}

.book-amount-label {
  color: rgb(255 255 255 / 76%);
  font-size: 11px;
  letter-spacing: 0.02em;
  line-height: 1.2;
}

.book-amount {
  overflow: hidden;
  color: #fff;
  font-size: 23px;
  font-weight: 700;
  line-height: 1.15;
  letter-spacing: -0.02em;
  font-variant-numeric: tabular-nums;
  text-overflow: ellipsis;
  text-shadow: 0 1px 3px rgb(0 0 0 / 16%);
  white-space: nowrap;
}

.book-divider {
  height: 1px;
  background: rgb(255 255 255 / 16%);
}

.book-meta {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 8px;
  min-width: 0;
}

.book-avatars {
  flex-shrink: 0;
  padding-left: 1px;
}

.book-avatar {
  border: 1.5px solid rgb(255 255 255 / 82%);
  background-color: rgb(255 255 255 / 32%);
  color: #fff;
  font-size: 11px;
  font-weight: 700;
}

.book-rest {
  display: inline-flex;
}

.book-rest-avatar {
  font-size: 10px;
  font-weight: 600;
}

.book-counts {
  overflow: hidden;
  color: rgb(255 255 255 / 80%);
  font-size: 11px;
  font-variant-numeric: tabular-nums;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.book-updated {
  margin-top: 8px;
  overflow: hidden;
  color: rgb(255 255 255 / 74%);
  font-size: 10px;
  line-height: 1.2;
  text-overflow: ellipsis;
  white-space: nowrap;
}

/* 空书位：书架上始终保留的「新建账本」入口 */
.book-slot {
  border-style: dashed;
  border-color: var(--eb-border);
  background: color-mix(in srgb, var(--eb-surface) 78%, transparent);
  color: var(--eb-text-secondary);
  text-align: center;
}

.book-slot:hover,
.book-slot:focus-visible {
  border-color: color-mix(in srgb, var(--eb-primary) 45%, var(--eb-border));
  background: color-mix(in srgb, var(--eb-primary) 5%, var(--eb-surface));
  transform: translateY(-4px);
  outline: none;
}

.book-slot-icon {
  display: grid;
  place-items: center;
  width: 46px;
  height: 46px;
  border: 1px dashed color-mix(in srgb, var(--eb-primary) 40%, var(--eb-border));
  border-radius: 14px;
  background: var(--eb-primary-soft);
  color: var(--eb-primary-soft-text);
}

.book-slot-title {
  color: var(--eb-text);
  font-size: 15px;
  font-weight: 600;
}

.book-slot-hint {
  max-width: 156px;
  color: var(--eb-text-tertiary);
  font-size: 12px;
  line-height: 1.5;
}
</style>

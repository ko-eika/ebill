<script setup lang="ts">
import { computed, ref } from 'vue'
import { useI18n } from 'vue-i18n'
import { useDialog, type DropdownOption } from 'naive-ui'
import { HistoryIcon, MoreIcon, PlusIcon, SearchIcon } from '@/components/icons'
import type { AiConversation } from '@/stores/ai'

const props = defineProps<{
  conversations: AiConversation[]
  activeId: string
  showHeader?: boolean
}>()

const emit = defineEmits<{
  select: [id: string]
  new: []
  rename: [id: string, title: string]
  delete: [id: string]
}>()

const { t, locale } = useI18n()
const dialog = useDialog()

const keyword = ref('')
const renameVisible = ref(false)
const renameTarget = ref<AiConversation | null>(null)
const renameValue = ref('')

const filtered = computed(() => {
  const kw = keyword.value.trim().toLowerCase()
  if (!kw) return props.conversations
  return props.conversations.filter((conversation) =>
    (conversation.title || t('aiAssistant.untitledChat'))
      .toLowerCase()
      .includes(kw),
  )
})

function formatTime(ts: number): string {
  const date = new Date(ts)
  const now = new Date()
  const sameDay =
    date.getFullYear() === now.getFullYear() &&
    date.getMonth() === now.getMonth() &&
    date.getDate() === now.getDate()
  if (sameDay) {
    return new Intl.DateTimeFormat(locale.value, {
      hour: '2-digit',
      minute: '2-digit',
    }).format(date)
  }
  return new Intl.DateTimeFormat(locale.value, {
    month: '2-digit',
    day: '2-digit',
  }).format(date)
}

function menuOptions(): DropdownOption[] {
  return [
    { key: 'rename', label: t('aiAssistant.renameChat') },
    { type: 'divider', key: 'divider' },
    { key: 'delete', label: t('aiAssistant.deleteChat') },
  ]
}

function onMenu(key: string, conversation: AiConversation): void {
  if (key === 'rename') {
    renameTarget.value = conversation
    renameValue.value = conversation.title || ''
    renameVisible.value = true
  } else if (key === 'delete') {
    dialog.warning({
      title: t('aiAssistant.deleteChatTitle'),
      content: t('aiAssistant.deleteChatConfirm'),
      positiveText: t('common.delete'),
      negativeText: t('common.cancel'),
      onPositiveClick: () => emit('delete', conversation.id),
    })
  }
}

function submitRename(): void {
  const target = renameTarget.value
  if (!target) return
  const value = renameValue.value.trim()
  if (!value) return
  emit('rename', target.id, value)
  renameVisible.value = false
}

function onRenameEnter(event: KeyboardEvent): void {
  if (event.isComposing || event.keyCode === 229) return
  event.preventDefault()
  submitRename()
}
</script>

<template>
  <n-el class="chat-history" :class="{ 'is-embedded': showHeader === false }">
    <n-el v-if="showHeader !== false" class="history-head">
      <n-el class="history-title">
        <HistoryIcon :size="16" />
        <n-el tag="span">{{ t('aiAssistant.history') }}</n-el>
      </n-el>
      <n-tooltip>
        <template #trigger>
          <n-button circle quaternary size="tiny" :aria-label="t('aiAssistant.newChat')" @click="emit('new')">
            <template #icon><PlusIcon :size="15" /></template>
          </n-button>
        </template>
        {{ t('aiAssistant.newChat') }}
      </n-tooltip>
    </n-el>

    <n-input
      v-model:value="keyword"
      size="small"
      clearable
      :placeholder="t('aiAssistant.searchChat')"
      class="history-search"
    >
      <template #prefix><SearchIcon :size="14" /></template>
    </n-input>

    <n-el class="history-scroll">
      <n-scrollbar>
        <n-el v-if="filtered.length === 0" class="history-empty">
          <n-text depth="3">
            {{ keyword.trim() ? t('aiAssistant.historyNoMatch') : t('aiAssistant.historyEmpty') }}
          </n-text>
        </n-el>
        <n-list v-else :show-divider="false" class="history-list">
          <n-list-item
            v-for="conversation in filtered"
            :key="conversation.id"
            class="history-item"
            :class="{ 'is-active': conversation.id === activeId }"
            @click="emit('select', conversation.id)"
          >
            <n-el class="history-item-main">
              <n-el tag="span" class="history-item-title">
                {{ conversation.title || t('aiAssistant.untitledChat') }}
              </n-el>
              <n-el tag="span" class="history-item-time">
                {{ formatTime(conversation.updatedAt) }}
              </n-el>
            </n-el>
            <n-el class="history-item-menu" @click.stop>
              <n-dropdown
                trigger="click"
                placement="bottom-end"
                :options="menuOptions()"
                @select="(key) => onMenu(String(key), conversation)"
              >
                <n-button quaternary circle size="tiny" :aria-label="t('aiAssistant.chatActions')">
                  <template #icon><MoreIcon :size="14" /></template>
                </n-button>
              </n-dropdown>
            </n-el>
          </n-list-item>
        </n-list>
      </n-scrollbar>
    </n-el>

    <n-modal
      v-model:show="renameVisible"
      preset="card"
      :title="t('aiAssistant.renameChat')"
      :style="{ width: 'min(400px, calc(100vw - 32px))' }"
    >
      <n-input
        v-model:value="renameValue"
        :maxlength="40"
        :placeholder="t('aiAssistant.renameChatPh')"
        @keydown.enter="onRenameEnter"
      />
      <template #footer>
        <n-space justify="end" :size="12">
          <n-button @click="renameVisible = false">{{ t('common.cancel') }}</n-button>
          <n-button type="primary" :disabled="!renameValue.trim()" @click="submitRename">
            {{ t('common.save') }}
          </n-button>
        </n-space>
      </template>
    </n-modal>
  </n-el>
</template>

<style scoped>
.chat-history {
  display: flex;
  flex-direction: column;
  gap: 10px;
  width: 100%;
  min-height: 0;
  height: 100%;
  padding: 12px 8px;
  border: 1px solid var(--eb-border);
  border-radius: 14px;
  background: var(--eb-surface);
}

.chat-history.is-embedded {
  padding: 0;
  border: none;
  border-radius: 0;
  background: transparent;
}

.history-head {
  display: flex;
  align-items: center;
  justify-content: space-between;
  padding: 0 4px 0 6px;
}

.history-title {
  display: inline-flex;
  align-items: center;
  gap: 6px;
  color: var(--eb-text);
  font-size: 13px;
  font-weight: 600;
}

.history-search {
  padding: 0 2px;
}

.history-scroll {
  flex: 1;
  min-height: 0;
}

.history-scroll :deep(.n-scrollbar) {
  height: 100%;
}

.history-empty {
  padding: 22px 8px;
  text-align: center;
  font-size: 12px;
}

.history-list {
  background: transparent;
}

.history-item {
  padding: 8px 6px 8px 10px;
  border-radius: 9px;
  cursor: pointer;
  transition: background 0.15s ease, color 0.15s ease;
}

.history-item :deep(.n-list-item__main) {
  display: flex;
  align-items: center;
  gap: 4px;
  width: 100%;
  min-width: 0;
}

.history-item:hover {
  background: var(--eb-surface-soft);
}

.history-item.is-active {
  background: var(--eb-primary-soft);
}

.history-item-main {
  display: flex;
  flex: 1;
  flex-direction: column;
  gap: 2px;
  min-width: 0;
}

.history-item-title {
  overflow: hidden;
  color: var(--eb-text);
  font-size: 12.5px;
  font-weight: 500;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.history-item.is-active .history-item-title {
  color: var(--eb-primary-soft-text);
}

.history-item-time {
  color: var(--eb-text-tertiary);
  font-size: 11px;
  font-variant-numeric: tabular-nums;
}

.history-item-menu {
  flex-shrink: 0;
  opacity: 0;
  transition: opacity 0.15s ease;
}

.history-item:hover .history-item-menu,
.history-item.is-active .history-item-menu,
.history-item-menu:focus-within {
  opacity: 1;
}
</style>

<script setup lang="ts">
import { computed, ref, watch } from 'vue'
import { useI18n } from 'vue-i18n'
import { useMessage, type UploadFileInfo } from 'naive-ui'
import { ChevronLeftIcon, FolderIcon, PlusIcon, UploadIcon } from '@/components/icons'
import { getApiErrorMessage } from '@/api/http'
import {
  createAttachmentFolder,
  fetchLedgerAttachments,
  uploadLedgerAttachment,
} from '@/api/ledgers'
import type {
  AttachmentFolder,
  BillAttachment,
  LedgerAttachment,
} from '@/mock/ledgers'
import { formatBytes } from '@/utils/format'

const props = defineProps<{
  show: boolean
  ledgerId: string
  selectedIds: string[]
  canUpload: boolean
  canManageAttachments: boolean
}>()

const emit = defineEmits<{
  'update:show': [value: boolean]
  uploading: [value: boolean]
  confirm: [attachments: BillAttachment[]]
}>()

const { t } = useI18n()
const message = useMessage()

const loading = ref(false)
const uploadingCount = ref(0)
const attachments = ref<LedgerAttachment[]>([])
const folders = ref<AttachmentFolder[]>([])
const currentFolderId = ref<string | null>(null)
const keyword = ref('')
const selected = ref<Set<string>>(new Set())
const processedFileIds = new Set<string>()
const dragging = ref(false)
let dragDepth = 0

interface DropUploadItem {
  file: File
  folderName: string | null
}

watch(
  uploadingCount,
  (count) => emit('uploading', count > 0),
  { immediate: true },
)

const boundIds = computed(() => new Set(props.selectedIds))

const currentFolder = computed(
  () => folders.value.find((folder) => folder.id === currentFolderId.value) ?? null,
)

const folderNameMap = computed(() => {
  const map = new Map<string, string>()
  for (const folder of folders.value) map.set(folder.id, folder.name)
  return map
})

function folderCount(folderId: string): number {
  return attachments.value.filter((item) => item.folderId === folderId).length
}

const displayedAttachments = computed(() => {
  const kw = keyword.value.trim().toLowerCase()
  return attachments.value.filter((item) => {
    if (currentFolderId.value === null) {
      if (item.folderId !== null) return false
    } else if (item.folderId !== currentFolderId.value) {
      return false
    }
    if (kw && !item.name.toLowerCase().includes(kw)) return false
    return true
  })
})

const isEmptyView = computed(
  () =>
    displayedAttachments.value.length === 0 &&
    (currentFolderId.value !== null || folders.value.length === 0),
)

async function load() {
  loading.value = true
  try {
    const result = await fetchLedgerAttachments(props.ledgerId)
    attachments.value = result.attachments
    folders.value = result.folders
  } catch (error) {
    message.error(getApiErrorMessage(error, t('common.errRequest')))
  } finally {
    loading.value = false
  }
}

watch(
  () => props.show,
  (show) => {
    if (!show) {
      dragging.value = false
      dragDepth = 0
      return
    }
    selected.value = new Set()
    currentFolderId.value = null
    keyword.value = ''
    void load()
  },
)

function isBound(id: string): boolean {
  return boundIds.value.has(id)
}

function isChecked(id: string): boolean {
  return isBound(id) || selected.value.has(id)
}

function toggleAttachment(attachment: LedgerAttachment) {
  if (isBound(attachment.id)) return
  const next = new Set(selected.value)
  if (next.has(attachment.id)) next.delete(attachment.id)
  else next.add(attachment.id)
  selected.value = next
}

function setChecked(id: string, checked: boolean) {
  if (isBound(id)) return
  const next = new Set(selected.value)
  if (checked) next.add(id)
  else next.delete(id)
  selected.value = next
}

function openFolder(folderId: string) {
  currentFolderId.value = folderId
  keyword.value = ''
}

function imageOf(attachment: LedgerAttachment): boolean {
  return attachment.type.startsWith('image/')
}

function badgeOf(name: string): string {
  const ext = name.split('.').pop() ?? ''
  return (ext || 'file').slice(0, 4).toUpperCase()
}

function upsertAttachment(attachment: LedgerAttachment) {
  const index = attachments.value.findIndex((item) => item.id === attachment.id)
  if (index >= 0) attachments.value.splice(index, 1, attachment)
  else attachments.value.unshift(attachment)
}

function readAsDataURL(file: File): Promise<string> {
  return new Promise((resolve, reject) => {
    const reader = new FileReader()
    reader.onload = () => resolve(String(reader.result))
    reader.onerror = () => reject(reader.error)
    reader.readAsDataURL(file)
  })
}

async function uploadOne(raw: File, folderId: string | null = currentFolderId.value) {
  if (!props.canUpload) return
  try {
    const data = await readAsDataURL(raw)
    const result = await uploadLedgerAttachment(props.ledgerId, {
      name: raw.name,
      type: raw.type || 'application/octet-stream',
      data,
      folderId,
    })
    if (result.duplicate) {
      message.info(t('attachments.duplicate'))
    }
    upsertAttachment(result.attachment)
    if (!isBound(result.attachment.id)) {
      const next = new Set(selected.value)
      next.add(result.attachment.id)
      selected.value = next
    }
  } catch (error) {
    message.error(getApiErrorMessage(error, t('attachments.uploadFailed')))
  }
}

function handleUploadFiles(files: UploadFileInfo[]) {
  if (!props.canUpload) return
  for (const file of files) {
    if (processedFileIds.has(file.id)) continue
    processedFileIds.add(file.id)
    const raw = file.file
    if (!raw) continue
    uploadingCount.value += 1
    void uploadOne(raw).finally(() => {
      uploadingCount.value = Math.max(0, uploadingCount.value - 1)
    })
  }
}

// ---------- 拖拽上传（与附件页一致：支持多文件 / 文件夹） ----------

function hasDraggedFiles(event: DragEvent): boolean {
  const types = event.dataTransfer?.types
  if (!types) return false
  return Array.from(types).includes('Files')
}

function onDragEnter(event: DragEvent) {
  if (!props.canUpload || !hasDraggedFiles(event)) return
  event.preventDefault()
  dragDepth += 1
  dragging.value = true
}

function onDragOver(event: DragEvent) {
  if (!props.canUpload || !hasDraggedFiles(event)) return
  event.preventDefault()
  if (event.dataTransfer) event.dataTransfer.dropEffect = 'copy'
  dragging.value = true
}

function onDragLeave(event: DragEvent) {
  if (!props.canUpload) return
  event.preventDefault()
  dragDepth = Math.max(0, dragDepth - 1)
  if (dragDepth === 0) dragging.value = false
}

function readDirectoryEntries(reader: FileSystemDirectoryReader): Promise<FileSystemEntry[]> {
  return new Promise((resolve, reject) => {
    const all: FileSystemEntry[] = []
    const readBatch = () => {
      reader.readEntries(
        (batch) => {
          if (batch.length === 0) {
            resolve(all)
            return
          }
          all.push(...batch)
          readBatch()
        },
        (error) => reject(error),
      )
    }
    readBatch()
  })
}

async function collectEntry(
  entry: FileSystemEntry,
  folderName: string | null,
  out: DropUploadItem[],
) {
  if (entry.isFile) {
    const file = await new Promise<File>((resolve, reject) => {
      ;(entry as FileSystemFileEntry).file(resolve, reject)
    })
    out.push({ file, folderName })
    return
  }
  if (entry.isDirectory) {
    const directory = entry as FileSystemDirectoryEntry
    // 账本附件文件夹只有一级，嵌套文件夹统一归入最顶层被拖入的文件夹
    const targetFolder = folderName ?? entry.name
    const children = await readDirectoryEntries(directory.createReader())
    for (const child of children) {
      await collectEntry(child, targetFolder, out)
    }
  }
}

async function ensureFolderForDrop(name: string, cache: Map<string, string>): Promise<string> {
  const cached = cache.get(name)
  if (cached) return cached
  const existing = folders.value.find((folder) => folder.name === name)
  if (existing) {
    cache.set(name, existing.id)
    return existing.id
  }
  const created = await createAttachmentFolder(props.ledgerId, name)
  folders.value = [...folders.value, created]
  cache.set(name, created.id)
  return created.id
}

async function processDropItems(items: DropUploadItem[]) {
  if (items.length === 0) return
  const folderCache = new Map<string, string>()
  for (const item of items) {
    let targetFolderId: string | null = currentFolderId.value
    if (item.folderName && props.canManageAttachments) {
      try {
        targetFolderId = await ensureFolderForDrop(item.folderName, folderCache)
      } catch (error) {
        message.error(getApiErrorMessage(error, t('attachments.uploadFailed')))
        continue
      }
    }
    uploadingCount.value += 1
    try {
      await uploadOne(item.file, targetFolderId)
    } finally {
      uploadingCount.value = Math.max(0, uploadingCount.value - 1)
    }
  }
}

function onDrop(event: DragEvent) {
  if (!props.canUpload) return
  event.preventDefault()
  dragDepth = 0
  dragging.value = false
  const dataTransfer = event.dataTransfer
  if (!dataTransfer) return

  const entries: FileSystemEntry[] = []
  const items = Array.from(dataTransfer.items ?? [])
  for (const item of items) {
    if (item.kind !== 'file') continue
    if (typeof item.webkitGetAsEntry === 'function') {
      const entry = item.webkitGetAsEntry()
      if (entry) entries.push(entry)
    }
  }

  const fallbackFiles = Array.from(dataTransfer.files ?? [])
  void (async () => {
    const collected: DropUploadItem[] = []
    if (entries.length > 0) {
      for (const entry of entries) {
        try {
          await collectEntry(entry, null, collected)
        } catch {
          // 单个条目读取失败时忽略，继续处理其他条目
        }
      }
    }
    if (collected.length === 0) {
      for (const file of fallbackFiles) collected.push({ file, folderName: null })
    }
    await processDropItems(collected)
  })()
}

function confirm() {
  if (selected.value.size === 0) return
  const picked: BillAttachment[] = attachments.value
    .filter((item) => selected.value.has(item.id) && !isBound(item.id))
    .map((item) => ({
      id: item.id,
      name: item.name,
      size: item.size,
      type: item.type,
      url: item.url,
    }))
  emit('confirm', picked)
  emit('update:show', false)
}
</script>

<template>
  <n-modal
    :show="show"
    preset="card"
    :title="t('attachments.pickerTitle')"
    :style="{ width: 'min(820px, calc(100vw - 32px))' }"
    :mask-closable="!uploadingCount"
    @update:show="emit('update:show', $event)"
  >
    <n-el
      class="picker-drop-zone"
      @dragenter="onDragEnter"
      @dragover="onDragOver"
      @dragleave="onDragLeave"
      @drop="onDrop"
    >
    <n-el class="picker-toolbar">
      <n-flex class="picker-location" align="center" :size="8" wrap>
        <n-button
          v-if="currentFolderId !== null"
          text
          type="primary"
          size="small"
          @click="currentFolderId = null"
        >
          <template #icon><ChevronLeftIcon :size="16" /></template>
          {{ t('attachments.allFiles') }}
        </n-button>
        <n-text strong class="picker-location-name">
          {{ currentFolder?.name ?? t('attachments.allFiles') }}
        </n-text>
        <n-tag size="small" round :bordered="false">
          {{
            currentFolderId === null
              ? t('attachments.folderCount', { n: attachments.length })
              : t('attachments.folderCount', { n: displayedAttachments.length })
          }}
        </n-tag>
      </n-flex>
      <n-flex align="center" :size="8" wrap>
        <n-input
          v-model:value="keyword"
          size="small"
          clearable
          class="picker-search"
          :placeholder="t('attachments.searchPh')"
        />
        <n-upload
          v-if="canUpload"
          :show-file-list="false"
          :default-upload="false"
          multiple
          accept="image/*,.pdf,.txt,.md,.csv,.json,.log,.doc,.docx,.xls,.xlsx"
          class="picker-upload"
          @update:file-list="handleUploadFiles"
        >
          <n-button size="small" type="primary">
            <template #icon><PlusIcon :size="15" /></template>
            {{ t('attachments.upload') }}
          </n-button>
        </n-upload>
      </n-flex>
    </n-el>

    <n-spin :show="loading || uploadingCount > 0">
      <n-el class="picker-body">
        <n-scrollbar style="height: 100%">
          <n-el v-if="isEmptyView" class="picker-empty">
            <n-empty :description="t('attachments.pickerEmpty')">
              <template #extra>
                <n-text depth="3">{{ t('attachments.pickerEmptyHint') }}</n-text>
              </template>
            </n-empty>
          </n-el>
          <n-el v-else class="picker-grid">
            <template v-if="currentFolderId === null">
              <n-el
                v-for="folder in folders"
                :key="folder.id"
                class="picker-card picker-folder"
                role="button"
                tabindex="0"
                @click="openFolder(folder.id)"
                @keydown.enter="openFolder(folder.id)"
              >
                <n-el class="picker-preview picker-folder-preview">
                  <n-el class="picker-folder-icon">
                    <FolderIcon :size="34" />
                  </n-el>
                </n-el>
                <n-el class="picker-info">
                  <n-el tag="span" class="picker-name" :title="folder.name">
                    {{ folder.name }}
                  </n-el>
                  <n-el tag="span" class="picker-meta">
                    {{ t('attachments.folderCount', { n: folderCount(folder.id) }) }}
                  </n-el>
                </n-el>
              </n-el>
            </template>

            <n-el
              v-for="attachment in displayedAttachments"
              :key="attachment.id"
              class="picker-card"
              :class="{
                'is-selected': isChecked(attachment.id),
                'is-bound': isBound(attachment.id),
              }"
              role="button"
              tabindex="0"
              @click="toggleAttachment(attachment)"
              @keydown.enter.prevent="toggleAttachment(attachment)"
            >
              <n-el class="picker-preview">
                <n-image
                  v-if="imageOf(attachment)"
                  :src="attachment.url"
                  :alt="attachment.name"
                  :preview-disabled="true"
                  :img-props="{ draggable: false }"
                  object-fit="cover"
                  class="picker-thumb"
                />
                <n-el v-else class="picker-badge">
                  {{ badgeOf(attachment.name) }}
                </n-el>
                <n-el class="picker-check" @click.stop>
                  <n-checkbox
                    :checked="isChecked(attachment.id)"
                    :disabled="isBound(attachment.id)"
                    @update:checked="setChecked(attachment.id, Boolean($event))"
                  />
                </n-el>
              </n-el>
              <n-el class="picker-info">
                <n-el tag="span" class="picker-name" :title="attachment.name">
                  {{ attachment.name }}
                </n-el>
                <n-el tag="span" class="picker-meta">
                  {{ formatBytes(attachment.size) }}
                  <template v-if="attachment.folderId && currentFolderId === null">
                    · {{ folderNameMap.get(attachment.folderId) ?? '' }}
                  </template>
                </n-el>
              </n-el>
            </n-el>
          </n-el>
        </n-scrollbar>
      </n-el>
    </n-spin>

    <n-el v-if="dragging" class="picker-drop-overlay">
      <n-el class="picker-drop-inner">
        <n-el class="picker-drop-icon"><UploadIcon :size="18" /></n-el>
        <n-el class="picker-drop-text">
          <n-el tag="strong" class="picker-drop-title">
            {{ t('attachments.dropTitle') }}
          </n-el>
          <n-el tag="span" class="picker-drop-sub">
            {{ t('attachments.dropSubtitle') }}
          </n-el>
        </n-el>
      </n-el>
    </n-el>
    </n-el>

    <template #footer>
      <n-flex align="center" justify="space-between" :size="12" wrap>
        <n-text depth="3" class="picker-selected-hint">
          {{ t('attachments.selectedCount', { n: selected.size }) }}
        </n-text>
        <n-space :size="12">
          <n-button
            :disabled="!!uploadingCount"
            @click="emit('update:show', false)"
          >
            {{ t('common.cancel') }}
          </n-button>
          <n-button
            type="primary"
            :disabled="selected.size === 0 || !!uploadingCount"
            :loading="!!uploadingCount"
            @click="confirm"
          >
            {{ t('common.save') }}
          </n-button>
        </n-space>
      </n-flex>
    </template>
  </n-modal>
</template>

<style scoped>
.picker-drop-zone {
  position: relative;
}

.picker-drop-overlay {
  position: absolute;
  inset: -4px;
  z-index: 20;
  display: flex;
  align-items: flex-start;
  justify-content: center;
  padding: 10px 12px;
  border: 2px dashed var(--eb-primary);
  border-radius: 12px;
  /* 只做轻微主题色描边提示，不遮挡下方附件内容 */
  background: color-mix(in srgb, var(--eb-primary) 5%, transparent);
  pointer-events: none;
}

.picker-drop-inner {
  display: flex;
  align-items: center;
  gap: 10px;
  padding: 7px 14px 7px 9px;
  border: 1px solid color-mix(in srgb, var(--eb-primary) 35%, var(--eb-border));
  border-radius: 12px;
  background: color-mix(in srgb, var(--eb-surface) 92%, transparent);
  backdrop-filter: blur(4px);
  box-shadow: 0 8px 24px var(--eb-shadow);
  text-align: left;
}

.picker-drop-icon {
  display: grid;
  place-items: center;
  flex-shrink: 0;
  width: 32px;
  height: 32px;
  border-radius: 10px;
  background: var(--eb-primary-soft);
  color: var(--eb-primary-soft-text);
}

.picker-drop-text {
  display: flex;
  flex-direction: column;
  gap: 1px;
}

.picker-drop-title {
  color: var(--eb-text);
  font-size: 13px;
  font-weight: 600;
  line-height: 1.3;
}

.picker-drop-sub {
  color: var(--eb-text-secondary);
  font-size: 11.5px;
  line-height: 1.3;
}

.picker-toolbar {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 10px;
  flex-wrap: wrap;
  margin-bottom: 12px;
}

.picker-location {
  min-width: 0;
}

.picker-location-name {
  font-size: 14px;
}

.picker-search {
  width: 170px;
}

.picker-upload {
  display: inline-flex;
  width: auto;
}

.picker-body {
  height: min(52vh, 430px);
  padding-right: 2px;
}

.picker-empty {
  display: grid;
  place-items: center;
  min-height: 220px;
}

.picker-grid {
  display: grid;
  grid-template-columns: repeat(auto-fill, minmax(154px, 1fr));
  gap: 10px;
  padding: 2px 4px 2px 0;
}

.picker-card {
  display: flex;
  flex-direction: column;
  height: 148px;
  overflow: hidden;
  border: 1px solid var(--eb-border);
  border-radius: 12px;
  background: var(--eb-surface);
  cursor: pointer;
  transition:
    border-color 0.15s ease,
    background 0.15s ease,
    box-shadow 0.15s ease;
}

.picker-card:hover,
.picker-card:focus-visible {
  border-color: color-mix(in srgb, var(--eb-primary) 40%, var(--eb-border));
  outline: none;
}

.picker-card.is-selected {
  border-color: var(--eb-primary);
  background: color-mix(in srgb, var(--eb-primary) 7%, var(--eb-surface));
  box-shadow: 0 0 0 1px var(--eb-primary);
}

.picker-card.is-bound {
  cursor: default;
}

.picker-preview {
  position: relative;
  display: flex;
  align-items: center;
  justify-content: center;
  flex-shrink: 0;
  height: 94px;
  overflow: hidden;
  background: var(--eb-surface-soft);
}

.picker-folder-preview {
  background: color-mix(in srgb, var(--eb-primary) 8%, var(--eb-surface-soft));
}

.picker-folder-icon {
  display: grid;
  place-items: center;
  width: 48px;
  height: 48px;
  border-radius: 13px;
  background: var(--eb-primary-soft);
  color: var(--eb-primary-soft-text);
}

.picker-thumb {
  display: block;
  width: 100%;
  height: 100%;
}

.picker-thumb :deep(img) {
  display: block;
  width: 100%;
  height: 100%;
  object-fit: cover;
  -webkit-user-drag: none;
}

.picker-badge {
  display: grid;
  place-items: center;
  width: 46px;
  height: 46px;
  border-radius: 12px;
  background: var(--eb-primary-soft);
  color: var(--eb-primary-soft-text);
  font-size: 11px;
  font-weight: 700;
  letter-spacing: 0.03em;
}

.picker-check {
  position: absolute;
  top: 6px;
  left: 6px;
  display: inline-flex;
  padding: 2px;
  border-radius: 6px;
  background: color-mix(in srgb, var(--eb-surface) 88%, transparent);
  line-height: 1;
}

.picker-info {
  display: flex;
  flex: 1;
  flex-direction: column;
  justify-content: center;
  gap: 2px;
  min-width: 0;
  padding: 6px 9px;
}

.picker-name {
  overflow: hidden;
  color: var(--eb-text);
  font-size: 12px;
  font-weight: 500;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.picker-meta {
  overflow: hidden;
  color: var(--eb-text-tertiary);
  font-size: 11px;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.picker-selected-hint {
  font-size: 12px;
}

@media (max-width: 640px) {
  .picker-search {
    width: 100%;
    flex: 1 1 100%;
  }

  .picker-body {
    height: min(48vh, 360px);
  }

  .picker-grid {
    grid-template-columns: repeat(auto-fill, minmax(134px, 1fr));
  }
}
</style>

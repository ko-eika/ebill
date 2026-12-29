<script setup lang="ts">
import { computed, ref, watch } from 'vue'
import { useI18n } from 'vue-i18n'
import { useRoute } from 'vue-router'
import { useDialog, useMessage, type DropdownOption, type UploadFileInfo } from 'naive-ui'
import AttachmentPreviewModal from '@/components/ledger/AttachmentPreviewModal.vue'
import { ChevronLeftIcon, FolderIcon, MoreIcon, PlusIcon, UploadIcon } from '@/components/icons'
import { getApiErrorMessage } from '@/api/http'
import {
  createAttachmentFolder,
  deleteAttachmentFolder,
  deleteLedgerAttachment,
  fetchLedgerAttachments,
  renameAttachmentFolder,
  updateLedgerAttachment,
  uploadLedgerAttachment,
} from '@/api/ledgers'
import {
  permissionsFor,
  type AttachmentFolder,
  type BillAttachment,
  type LedgerAttachment,
} from '@/mock/ledgers'
import { useAuthStore } from '@/stores/auth'
import { useLedgerStore } from '@/stores/ledgers'
import { formatBytes } from '@/utils/format'

const { t } = useI18n()
const route = useRoute()
const auth = useAuthStore()
const store = useLedgerStore()
const dialog = useDialog()
const message = useMessage()

const ledger = computed(() => store.getLedger(String(route.params.id ?? '')))
const ledgerId = computed(() => String(route.params.id ?? ''))
const canWrite = computed(() =>
  permissionsFor(ledger.value, auth.user?.id).canWrite,
)
const canManageAttachments = computed(() =>
  permissionsFor(ledger.value, auth.user?.id).canManageAttachments,
)

const folders = ref<AttachmentFolder[]>([])
const attachments = ref<LedgerAttachment[]>([])
const loading = ref(false)
const loadError = ref('')
const currentFolderId = ref<string | null>(null)
const keyword = ref('')
const uploadingCount = ref(0)
const previewVisible = ref(false)
const previewAttachment = ref<BillAttachment | null>(null)
const processedFileIds = new Set<string>()
const dragging = ref(false)
let dragDepth = 0
const draggingAttachmentId = ref<string | null>(null)
const dragOverFolderId = ref<string | null>(null)

interface DropUploadItem {
  file: File
  /** 顶层被拖入的文件夹名；null 表示直接拖入的文件 */
  folderName: string | null
}

// 文件夹 / 重命名弹窗状态
const folderModalVisible = ref(false)
const folderEditing = ref<AttachmentFolder | null>(null)
const folderName = ref('')
const renamingVisible = ref(false)
const renameTarget = ref<LedgerAttachment | null>(null)
const renameValue = ref('')
const saving = ref(false)

const currentFolder = computed(
  () => folders.value.find((folder) => folder.id === currentFolderId.value) ?? null,
)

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

async function loadAttachments() {
  if (!ledgerId.value) return
  loading.value = true
  loadError.value = ''
  try {
    const result = await fetchLedgerAttachments(ledgerId.value)
    folders.value = result.folders
    attachments.value = result.attachments
    if (
      currentFolderId.value !== null &&
      !result.folders.some((folder) => folder.id === currentFolderId.value)
    ) {
      currentFolderId.value = null
    }
  } catch (error) {
    loadError.value = getApiErrorMessage(error, t('common.errRequest'))
  } finally {
    loading.value = false
  }
}

watch(
  ledgerId,
  () => {
    currentFolderId.value = null
    keyword.value = ''
    void loadAttachments()
  },
  { immediate: true },
)

function upsertAttachment(attachment: LedgerAttachment) {
  const index = attachments.value.findIndex((item) => item.id === attachment.id)
  if (index >= 0) {
    attachments.value.splice(index, 1, attachment)
  } else {
    attachments.value.unshift(attachment)
  }
}

function isImage(attachment: BillAttachment): boolean {
  return attachment.type.startsWith('image/')
}

function badgeOf(name: string): string {
  const ext = name.split('.').pop() ?? ''
  return (ext || 'file').slice(0, 4).toUpperCase()
}

function openFolder(folderId: string) {
  currentFolderId.value = folderId
  keyword.value = ''
}

function openPreview(attachment: LedgerAttachment) {
  if (isImage(attachment)) return
  previewAttachment.value = attachment
  previewVisible.value = true
}

// ---------- 上传 ----------

function readAsDataURL(file: File): Promise<string> {
  return new Promise((resolve, reject) => {
    const reader = new FileReader()
    reader.onload = () => resolve(String(reader.result))
    reader.onerror = () => reject(reader.error)
    reader.readAsDataURL(file)
  })
}

async function uploadOne(raw: File, folderId: string | null) {
  if (!canWrite.value) return
  try {
    const data = await readAsDataURL(raw)
    const result = await uploadLedgerAttachment(ledgerId.value, {
      name: raw.name,
      type: raw.type || 'application/octet-stream',
      data,
      folderId,
    })
    if (result.duplicate) {
      message.info(t('attachments.duplicate'))
    }
    upsertAttachment(result.attachment)
  } catch (error) {
    message.error(getApiErrorMessage(error, t('attachments.uploadFailed')))
  }
}

function handleUploadFiles(files: UploadFileInfo[]) {
  if (!canWrite.value) return
  for (const file of files) {
    if (processedFileIds.has(file.id)) continue
    processedFileIds.add(file.id)
    const raw = file.file
    if (!raw) continue
    uploadingCount.value += 1
    void uploadOne(raw, currentFolderId.value).finally(() => {
      uploadingCount.value = Math.max(0, uploadingCount.value - 1)
    })
  }
}

// ---------- 拖拽上传（支持多文件 / 文件夹） ----------

function hasDraggedFiles(event: DragEvent): boolean {
  const types = event.dataTransfer?.types
  if (!types) return false
  return Array.from(types).includes('Files')
}

function onDragEnter(event: DragEvent) {
  if (!canWrite.value || !hasDraggedFiles(event)) return
  event.preventDefault()
  dragDepth += 1
  dragging.value = true
}

function onDragOver(event: DragEvent) {
  if (!canWrite.value || !hasDraggedFiles(event)) return
  event.preventDefault()
  if (event.dataTransfer) event.dataTransfer.dropEffect = 'copy'
  dragging.value = true
}

function onDragLeave(event: DragEvent) {
  if (!canWrite.value) return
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
  const created = await createAttachmentFolder(ledgerId.value, name)
  folders.value = [...folders.value, created]
  cache.set(name, created.id)
  return created.id
}

async function processDropItems(items: DropUploadItem[]) {
  if (items.length === 0) return
  const folderCache = new Map<string, string>()
  for (const item of items) {
    let targetFolderId: string | null = currentFolderId.value
    // 拖入文件夹自动建目录属于附件管理操作；无管理权限时把文件上传到当前目录
    if (item.folderName && canManageAttachments.value) {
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
  if (!canWrite.value) return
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

// ---------- 文件夹操作 ----------

function openNewFolder() {
  if (!canManageAttachments.value) return
  folderEditing.value = null
  folderName.value = ''
  folderModalVisible.value = true
}

function openRenameFolder(folder: AttachmentFolder) {
  if (!canManageAttachments.value) return
  folderEditing.value = folder
  folderName.value = folder.name
  folderModalVisible.value = true
}

async function submitFolder() {
  const name = folderName.value.trim()
  if (!name) {
    message.warning(t('categories.reqName'))
    return
  }
  saving.value = true
  try {
    if (folderEditing.value) {
      const updated = await renameAttachmentFolder(
        ledgerId.value,
        folderEditing.value.id,
        name,
      )
      const index = folders.value.findIndex((item) => item.id === updated.id)
      if (index >= 0) folders.value.splice(index, 1, updated)
      message.success(t('attachments.folderRenamed'))
    } else {
      const created = await createAttachmentFolder(ledgerId.value, name)
      folders.value = [...folders.value, created]
      message.success(t('attachments.folderCreated'))
    }
    folderModalVisible.value = false
  } catch (error) {
    message.error(getApiErrorMessage(error, t('attachments.folderExists')))
  } finally {
    saving.value = false
  }
}

function confirmDeleteFolder(folder: AttachmentFolder) {
  if (!canManageAttachments.value) return
  dialog.warning({
    title: t('attachments.deleteFolder'),
    content: t('attachments.deleteFolderConfirm', { name: folder.name }),
    positiveText: t('common.delete'),
    negativeText: t('common.cancel'),
    onPositiveClick: async () => {
      try {
        await deleteAttachmentFolder(ledgerId.value, folder.id)
        folders.value = folders.value.filter((item) => item.id !== folder.id)
        attachments.value = attachments.value.map((item) =>
          item.folderId === folder.id ? { ...item, folderId: null } : item,
        )
        if (currentFolderId.value === folder.id) currentFolderId.value = null
        message.success(t('attachments.folderDeleted'))
      } catch (error) {
        message.error(getApiErrorMessage(error, t('common.errRequest')))
      }
    },
  })
}

function folderMenu(): DropdownOption[] {
  return [
    { key: 'rename', label: t('attachments.renameFolder') },
    { key: 'delete', label: t('attachments.deleteFolder') },
  ]
}

function onFolderMenu(key: string, folder: AttachmentFolder) {
  if (key === 'rename') openRenameFolder(folder)
  else if (key === 'delete') confirmDeleteFolder(folder)
}

// ---------- 附件操作 ----------

function fileMenu(): DropdownOption[] {
  const moveOptions: DropdownOption[] = [
    { key: 'move:root', label: t('attachments.moveRoot') },
    ...folders.value.map((folder) => ({
      key: `move:${folder.id}`,
      label: folder.name,
    })),
  ]
  return [
    { key: 'preview', label: t('attachments.openPreview') },
    { key: 'rename', label: t('attachments.rename') },
    {
      key: 'move',
      label: t('attachments.moveTo'),
      children: moveOptions,
    },
    { type: 'divider', key: 'divider' },
    { key: 'delete', label: t('attachments.delete') },
  ]
}

function openRenameAttachment(attachment: LedgerAttachment) {
  if (!canManageAttachments.value) return
  renameTarget.value = attachment
  renameValue.value = attachment.name
  renamingVisible.value = true
}

async function submitRename() {
  const target = renameTarget.value
  const name = renameValue.value.trim()
  if (!target || !name) return
  saving.value = true
  try {
    const updated = await updateLedgerAttachment(ledgerId.value, target.id, { name })
    upsertAttachment(updated)
    message.success(t('attachments.renameSuccess'))
    renamingVisible.value = false
  } catch (error) {
    message.error(getApiErrorMessage(error, t('common.errRequest')))
  } finally {
    saving.value = false
  }
}

async function moveAttachment(attachment: LedgerAttachment, folderId: string | null) {
  try {
    const updated = await updateLedgerAttachment(ledgerId.value, attachment.id, {
      folderId,
    })
    upsertAttachment(updated)
    message.success(t('attachments.moveSuccess'))
  } catch (error) {
    message.error(getApiErrorMessage(error, t('common.errRequest')))
  }
}

function onAttachmentDragStart(event: DragEvent, attachment: LedgerAttachment) {
  if (!canManageAttachments.value || !event.dataTransfer) {
    event.preventDefault()
    return
  }
  draggingAttachmentId.value = attachment.id
  event.dataTransfer.effectAllowed = 'move'
  event.dataTransfer.setData('application/x-eb-attachment', attachment.id)
  event.dataTransfer.setData('text/plain', attachment.name)
}

function onAttachmentDragEnd() {
  draggingAttachmentId.value = null
  dragOverFolderId.value = null
}

function onFolderDragOver(event: DragEvent, folder: AttachmentFolder) {
  if (!canManageAttachments.value) return
  const types = Array.from(event.dataTransfer?.types ?? [])
  if (
    !draggingAttachmentId.value &&
    !types.includes('application/x-eb-attachment')
  ) {
    return
  }
  event.preventDefault()
  if (event.dataTransfer) event.dataTransfer.dropEffect = 'move'
  dragOverFolderId.value = folder.id
}

function onFolderDragLeave(event: DragEvent, folder: AttachmentFolder) {
  if (dragOverFolderId.value !== folder.id) return
  const related = event.relatedTarget as Node | null
  const currentTarget = event.currentTarget as HTMLElement | null
  if (!related || !currentTarget || !currentTarget.contains(related)) {
    dragOverFolderId.value = null
  }
}

function onFolderDrop(event: DragEvent, folder: AttachmentFolder) {
  if (!canManageAttachments.value) return
  event.preventDefault()
  event.stopPropagation()
  const attachmentId =
    event.dataTransfer?.getData('application/x-eb-attachment') ||
    draggingAttachmentId.value
  dragOverFolderId.value = null
  draggingAttachmentId.value = null
  if (!attachmentId) return
  const attachment = attachments.value.find((item) => item.id === attachmentId)
  if (!attachment || attachment.folderId === folder.id) return
  void moveAttachment(attachment, folder.id)
}

function confirmDeleteAttachment(attachment: LedgerAttachment) {
  if (!canManageAttachments.value) return
  const usage =
    attachment.usageCount > 0
      ? t('attachments.deleteUsage', { n: attachment.usageCount })
      : t('attachments.deleteUnused')
  dialog.warning({
    title: t('attachments.delete'),
    content: t('attachments.deleteConfirm', { name: attachment.name, usage }),
    positiveText: t('common.delete'),
    negativeText: t('common.cancel'),
    onPositiveClick: async () => {
      try {
        await deleteLedgerAttachment(ledgerId.value, attachment.id)
        attachments.value = attachments.value.filter((item) => item.id !== attachment.id)
        message.success(t('attachments.deleteSuccess'))
      } catch (error) {
        message.error(getApiErrorMessage(error, t('common.errRequest')))
      }
    },
  })
}

function onFileMenu(key: string, attachment: LedgerAttachment) {
  if (key === 'preview') {
    openPreview(attachment)
  } else if (key === 'rename') {
    openRenameAttachment(attachment)
  } else if (key === 'delete') {
    confirmDeleteAttachment(attachment)
  } else if (key.startsWith('move:')) {
    const folderId = key.slice('move:'.length)
    void moveAttachment(attachment, folderId === 'root' ? null : folderId)
  }
}
</script>

<template>
  <n-el
    v-if="ledger"
    class="attachments-tab"
    @dragenter="onDragEnter"
    @dragover="onDragOver"
    @dragleave="onDragLeave"
    @drop="onDrop"
  >
    <n-card class="attachments-toolbar-card" :bordered="true" content-style="padding: 12px 16px;">
      <n-flex align="center" justify="space-between" :size="12" wrap>
        <n-flex align="center" :size="8" wrap>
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
          <n-text strong class="location-name">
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
            class="attachments-search"
            :placeholder="t('attachments.searchPh')"
          />
          <n-button
            v-if="canManageAttachments"
            size="small"
            secondary
            @click="openNewFolder"
          >
            <template #icon><FolderIcon :size="15" /></template>
            {{ t('attachments.newFolder') }}
          </n-button>
          <n-upload
            v-if="canWrite"
            :show-file-list="false"
            :default-upload="false"
            multiple
            accept="image/*,.pdf,.txt,.md,.csv,.json,.log,.doc,.docx,.xls,.xlsx"
            @update:file-list="handleUploadFiles"
          >
            <n-button size="small" type="primary">
              <template #icon><PlusIcon :size="15" /></template>
              {{ t('attachments.upload') }}
            </n-button>
          </n-upload>
        </n-flex>
      </n-flex>
    </n-card>

    <n-alert v-if="loadError" type="error" :bordered="false">
      <n-flex justify="space-between" align="center">
        <n-el tag="span">{{ loadError }}</n-el>
        <n-button text type="error" @click="loadAttachments">
          {{ t('common.retry') }}
        </n-button>
      </n-flex>
    </n-alert>

    <n-el class="attachments-scroll">
      <n-spin :show="loading || uploadingCount > 0">
        <n-el v-if="!isEmptyView" class="file-grid">
          <template v-if="currentFolderId === null">
            <n-card
              v-for="folder in folders"
              :key="folder.id"
              size="small"
              :bordered="true"
              class="file-card folder-card"
              :class="{ 'is-drop-target': dragOverFolderId === folder.id }"
              content-style="padding: 0;"
              role="button"
              tabindex="0"
              @click="openFolder(folder.id)"
              @keydown.enter="openFolder(folder.id)"
              @dragover="onFolderDragOver($event, folder)"
              @dragleave="onFolderDragLeave($event, folder)"
              @drop="onFolderDrop($event, folder)"
            >
              <n-el class="file-preview folder-preview">
                <n-el class="folder-big-icon">
                  <FolderIcon :size="44" />
                </n-el>
              </n-el>
              <n-el class="file-info">
                <n-el class="file-name-row">
                  <n-el tag="span" class="file-name" :title="folder.name">
                    {{ folder.name }}
                  </n-el>
                  <n-el v-if="canManageAttachments" class="file-menu" @click.stop>
                    <n-dropdown
                      trigger="click"
                      placement="bottom-end"
                      :options="folderMenu()"
                      @select="(key: string | number) => onFolderMenu(String(key), folder)"
                    >
                      <n-button quaternary circle size="tiny">
                        <template #icon><MoreIcon :size="14" /></template>
                      </n-button>
                    </n-dropdown>
                  </n-el>
                </n-el>
                <n-el class="file-meta">
                  {{ t('attachments.folderCount', { n: folderCount(folder.id) }) }}
                </n-el>
              </n-el>
            </n-card>
          </template>

          <n-card
            v-for="attachment in displayedAttachments"
            :key="attachment.id"
            size="small"
            :bordered="true"
            class="file-card"
            :class="{ 'is-dragging': draggingAttachmentId === attachment.id }"
            content-style="padding: 0;"
            :draggable="canManageAttachments"
            @dragstart="onAttachmentDragStart($event, attachment)"
            @dragend="onAttachmentDragEnd"
          >
            <n-el
              class="file-preview"
              :class="{ 'is-file': !isImage(attachment) }"
              role="button"
              tabindex="0"
              :aria-label="t('attachments.openPreview')"
              @click="openPreview(attachment)"
              @keydown.enter="openPreview(attachment)"
            >
              <n-image
                v-if="isImage(attachment)"
                :src="attachment.url"
                :alt="attachment.name"
                object-fit="cover"
                :img-props="{ draggable: false }"
                class="file-thumb"
              />
              <n-el v-else class="file-badge">
                {{ badgeOf(attachment.name) }}
              </n-el>
            </n-el>
            <n-el class="file-info">
              <n-el class="file-name-row">
                <n-el tag="span" class="file-name" :title="attachment.name">
                  {{ attachment.name }}
                </n-el>
                <n-el v-if="canManageAttachments" class="file-menu">
                  <n-dropdown
                    trigger="click"
                    placement="bottom-end"
                    :options="fileMenu()"
                    @select="(key: string | number) => onFileMenu(String(key), attachment)"
                  >
                    <n-button quaternary circle size="tiny">
                      <template #icon><MoreIcon :size="14" /></template>
                    </n-button>
                  </n-dropdown>
                </n-el>
              </n-el>
              <n-el class="file-meta">
                <n-el tag="span">{{ formatBytes(attachment.size) }}</n-el>
                <n-el tag="span" class="sep">·</n-el>
                <n-el tag="span">
                  {{
                    attachment.usageCount > 0
                      ? t('attachments.usages', { n: attachment.usageCount })
                      : t('attachments.unused')
                  }}
                </n-el>
              </n-el>
            </n-el>
          </n-card>
        </n-el>
      </n-spin>
    </n-el>

    <!-- 新建 / 重命名文件夹 -->
    <n-modal
      v-model:show="folderModalVisible"
      preset="card"
      :title="
        folderEditing
          ? t('attachments.renameFolderTitle')
          : t('attachments.newFolder')
      "
      :style="{ width: 'min(420px, calc(100vw - 32px))' }"
      :mask-closable="!saving"
    >
      <n-input
        v-model:value="folderName"
        :placeholder="t('attachments.folderNamePh')"
        :maxlength="40"
        @keydown.enter="submitFolder"
      />
      <template #footer>
        <n-space justify="end" :size="12">
          <n-button :disabled="saving" @click="folderModalVisible = false">
            {{ t('common.cancel') }}
          </n-button>
          <n-button type="primary" :loading="saving" @click="submitFolder">
            {{ t('common.save') }}
          </n-button>
        </n-space>
      </template>
    </n-modal>

    <!-- 重命名附件 -->
    <n-modal
      v-model:show="renamingVisible"
      preset="card"
      :title="t('attachments.renameTitle')"
      :style="{ width: 'min(420px, calc(100vw - 32px))' }"
      :mask-closable="!saving"
    >
      <n-input
        v-model:value="renameValue"
        :placeholder="t('attachments.renamePh')"
        :maxlength="255"
        @keydown.enter="submitRename"
      />
      <template #footer>
        <n-space justify="end" :size="12">
          <n-button :disabled="saving" @click="renamingVisible = false">
            {{ t('common.cancel') }}
          </n-button>
          <n-button type="primary" :loading="saving" @click="submitRename">
            {{ t('common.save') }}
          </n-button>
        </n-space>
      </template>
    </n-modal>

    <AttachmentPreviewModal
      v-model:show="previewVisible"
      :attachment="previewAttachment"
    />

    <!-- 拖拽上传覆盖层 -->
    <n-el v-if="dragging" class="attachments-drop-overlay">
      <n-el class="attachments-drop-inner">
        <n-el class="attachments-drop-icon"><UploadIcon :size="20" /></n-el>
        <n-el class="attachments-drop-text">
          <n-el tag="strong" class="attachments-drop-title">
            {{ t('attachments.dropTitle') }}
          </n-el>
          <n-el tag="span" class="attachments-drop-sub">
            {{ t('attachments.dropSubtitle') }}
          </n-el>
        </n-el>
      </n-el>
    </n-el>
  </n-el>
</template>

<style scoped>
.attachments-tab {
  position: relative;
  display: grid;
  gap: 14px;
}

.attachments-drop-overlay {
  position: absolute;
  inset: 0;
  z-index: 20;
  display: flex;
  align-items: flex-start;
  justify-content: center;
  padding: 10px 12px;
  border: 2px dashed var(--eb-primary);
  border-radius: 16px;
  /* 只做轻微主题色描边提示，不遮挡下方附件内容 */
  background: color-mix(in srgb, var(--eb-primary) 5%, transparent);
  pointer-events: none;
}

.attachments-drop-inner {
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

.attachments-drop-icon {
  display: grid;
  place-items: center;
  flex-shrink: 0;
  width: 34px;
  height: 34px;
  border-radius: 10px;
  background: var(--eb-primary-soft);
  color: var(--eb-primary-soft-text);
}

.attachments-drop-text {
  display: flex;
  flex-direction: column;
  gap: 1px;
}

.attachments-drop-title {
  color: var(--eb-text);
  font-size: 13px;
  font-weight: 600;
  line-height: 1.3;
}

.attachments-drop-sub {
  color: var(--eb-text-secondary);
  font-size: 11.5px;
  line-height: 1.3;
}

.attachments-toolbar-card {
  border-radius: 14px;
}

.attachments-search {
  width: 200px;
}

.attachments-toolbar-card :deep(.n-upload) {
  display: inline-flex;
  width: auto;
}

.location-name {
  font-size: 14px;
}

.file-grid {
  display: grid;
  grid-template-columns: repeat(auto-fill, minmax(190px, 1fr));
  gap: 12px;
}

/* 文件夹与附件使用同尺寸卡片 */
.file-card {
  position: relative;
  display: flex;
  flex-direction: column;
  height: 186px;
  overflow: hidden;
  border-radius: 12px;
  transition:
    border-color 0.15s ease,
    box-shadow 0.15s ease,
    opacity 0.15s ease,
    background-color 0.15s ease;
}

.file-card:hover {
  border-color: color-mix(in srgb, var(--eb-text-tertiary) 35%, var(--eb-border));
  box-shadow: 0 6px 18px var(--eb-shadow);
}

.file-card[draggable='true'] {
  cursor: grab;
}

.file-card.is-dragging {
  opacity: 0.45;
}

.file-card.is-drop-target {
  border-color: var(--eb-primary);
  background: color-mix(in srgb, var(--eb-primary) 8%, var(--eb-surface));
  box-shadow: 0 0 0 2px var(--eb-primary-ring);
}

.folder-card {
  cursor: pointer;
}

.folder-preview {
  background: color-mix(in srgb, var(--eb-primary) 8%, var(--eb-surface-soft));
  cursor: pointer;
}

.folder-big-icon {
  display: grid;
  place-items: center;
  width: 64px;
  height: 64px;
  border-radius: 16px;
  background: var(--eb-primary-soft);
  color: var(--eb-primary-soft-text);
  transition: transform 0.15s ease;
}

.folder-card.is-drop-target .folder-big-icon {
  transform: scale(1.12);
}

.file-preview {
  position: relative;
  display: flex;
  align-items: center;
  justify-content: center;
  flex-shrink: 0;
  height: 128px;
  overflow: hidden;
  background: var(--eb-surface-soft);
  cursor: pointer;
}

.file-preview.is-file {
  background: color-mix(in srgb, var(--eb-primary) 6%, var(--eb-surface-soft));
}

.file-thumb {
  display: block;
  width: 100%;
  height: 100%;
}

.file-thumb :deep(img) {
  display: block;
  width: 100%;
  height: 100%;
  object-fit: cover;
  -webkit-user-drag: none;
  user-select: none;
}

.file-badge {
  display: grid;
  place-items: center;
  width: 56px;
  height: 56px;
  border-radius: 14px;
  background: var(--eb-primary-soft);
  color: var(--eb-primary-soft-text);
  font-size: 12px;
  font-weight: 700;
  letter-spacing: 0.04em;
}

.file-info {
  display: flex;
  flex: 1;
  flex-direction: column;
  justify-content: center;
  gap: 3px;
  min-width: 0;
  padding: 8px 8px 8px 12px;
}

.file-menu {
  display: inline-flex;
  flex-shrink: 0;
}

.file-name-row {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 4px;
  min-width: 0;
}

.file-name {
  overflow: hidden;
  color: var(--eb-text);
  font-size: 12.5px;
  font-weight: 500;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.file-meta {
  display: flex;
  align-items: center;
  gap: 4px;
  overflow: hidden;
  color: var(--eb-text-tertiary);
  font-size: 11px;
  white-space: nowrap;
}

.file-meta .sep {
  opacity: 0.6;
}

.attachments-empty {
  display: grid;
  place-items: center;
  padding: 48px 16px;
  border: 1px dashed var(--eb-border);
  border-radius: 14px;
  background: var(--eb-surface);
}

/* 宽屏桌面端：工具栏固定，附件内容区滚动 */
@media (min-width: 1366px) {
  .attachments-tab {
    display: flex;
    flex-direction: column;
    flex: 1;
    height: 100%;
    min-height: 0;
  }

  .attachments-toolbar-card {
    flex-shrink: 0;
  }

  .attachments-scroll {
    flex: 1;
    min-height: 0;
    padding-right: 4px;
    overflow-y: auto;
    overscroll-behavior: contain;
    scrollbar-width: thin;
    scrollbar-color: var(--eb-border) transparent;
  }
}

@media (max-width: 640px) {
  .attachments-search {
    flex: 1 1 100%;
    width: 100%;
  }

  .file-grid {
    grid-template-columns: repeat(auto-fill, minmax(150px, 1fr));
  }
}
</style>

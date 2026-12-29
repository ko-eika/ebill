<script setup lang="ts">
import { ref, watch } from 'vue'
import { useI18n } from 'vue-i18n'
import AttachmentPickerModal from './AttachmentPickerModal.vue'
import AttachmentPreviewModal from './AttachmentPreviewModal.vue'
import { AttachIcon, CloseIcon } from '@/components/icons'
import type { BillAttachment } from '@/mock/ledgers'
import { formatBytes } from '@/utils/format'

const props = defineProps<{
  ledgerId: string
  modelValue: BillAttachment[]
  canUpload: boolean
  canManageAttachments: boolean
}>()

const emit = defineEmits<{
  'update:modelValue': [value: BillAttachment[]]
  uploading: [value: boolean]
}>()

const { t } = useI18n()

const localValue = ref<BillAttachment[]>([...(props.modelValue ?? [])])
const pickerVisible = ref(false)
const previewVisible = ref(false)
const previewAttachment = ref<BillAttachment | null>(null)

watch(
  () => props.modelValue,
  (value) => {
    localValue.value = [...(value ?? [])]
  },
  { deep: true },
)

function commit(next: BillAttachment[]) {
  localValue.value = next
  emit('update:modelValue', next)
}

function appendAttachments(items: BillAttachment[]) {
  const existing = new Set(localValue.value.map((item) => item.id))
  const additions = items.filter((item) => !existing.has(item.id))
  if (additions.length === 0) return
  commit([...localValue.value, ...additions])
}

function removeAttachment(id: string) {
  commit(localValue.value.filter((item) => item.id !== id))
}

function badgeOf(name: string): string {
  const ext = name.split('.').pop() ?? ''
  return (ext || 'file').slice(0, 4).toUpperCase()
}

function openPreview(attachment: BillAttachment) {
  if (attachment.type.startsWith('image/')) return
  previewAttachment.value = attachment
  previewVisible.value = true
}
</script>

<template>
  <n-el class="attachment-field">
    <n-el class="attachment-grid">
      <n-el
        v-for="attachment in localValue"
        :key="attachment.id"
        class="attachment-tile"
      >
        <n-el class="attachment-preview">
          <n-image
            v-if="attachment.type.startsWith('image/')"
            :src="attachment.url"
            :alt="attachment.name"
            object-fit="cover"
            class="attachment-thumb"
            :img-props="{ draggable: false }"
          />
          <n-el
            v-else
            tag="span"
            class="attachment-badge"
            role="button"
            tabindex="0"
            :title="t('attachments.openPreview')"
            @click="openPreview(attachment)"
            @keydown.enter="openPreview(attachment)"
          >
            {{ badgeOf(attachment.name) }}
          </n-el>
        </n-el>
        <n-el class="attachment-meta">
          <n-el tag="span" class="attachment-name" :title="attachment.name">
            {{ attachment.name }}
          </n-el>
          <n-el tag="span" class="attachment-size">
            {{ formatBytes(attachment.size) }}
          </n-el>
        </n-el>
        <n-button
          quaternary
          circle
          size="tiny"
          class="attachment-remove"
          :aria-label="t('common.delete')"
          @click="removeAttachment(attachment.id)"
        >
          <template #icon><CloseIcon :size="14" /></template>
        </n-button>
      </n-el>

      <n-el
        class="attachment-tile attachment-add"
        role="button"
        tabindex="0"
        :aria-label="t('attachments.addFile')"
        @click="pickerVisible = true"
        @keydown.enter="pickerVisible = true"
      >
        <n-el class="attachment-add-icon"><AttachIcon :size="18" /></n-el>
        <n-el class="attachment-add-text">
          <n-el tag="strong" class="attachment-add-title">
            {{ t('attachments.addFile') }}
          </n-el>
          <n-el tag="span" class="attachment-add-hint">
            {{ t('attachments.addFileHint') }}
          </n-el>
        </n-el>
      </n-el>
    </n-el>

    <AttachmentPickerModal
      v-model:show="pickerVisible"
      :ledger-id="ledgerId"
      :selected-ids="localValue.map((item) => item.id)"
      :can-upload="canUpload"
      :can-manage-attachments="canManageAttachments"
      @uploading="emit('uploading', $event)"
      @confirm="appendAttachments"
    />
    <AttachmentPreviewModal
      v-model:show="previewVisible"
      :attachment="previewAttachment"
    />
  </n-el>
</template>

<style scoped>
.attachment-field {
  width: 100%;
}

.attachment-grid {
  display: grid;
  grid-template-columns: repeat(3, minmax(0, 1fr));
  gap: 8px;
  width: 100%;
}

.attachment-tile {
  display: flex;
  align-items: center;
  gap: 8px;
  min-width: 0;
  height: 56px;
  padding: 8px;
  border: 1px solid var(--eb-border);
  border-radius: 10px;
  background: var(--eb-surface-soft);
}

.attachment-preview {
  display: flex;
  align-items: center;
  justify-content: center;
  flex-shrink: 0;
  width: 36px;
  height: 36px;
  overflow: hidden;
  border-radius: 8px;
  background: var(--eb-primary-soft);
}

.attachment-thumb {
  display: block;
  width: 100%;
  height: 100%;
}

.attachment-thumb :deep(img) {
  display: block;
  width: 100%;
  height: 100%;
  object-fit: cover;
}

.attachment-badge {
  display: grid;
  place-items: center;
  width: 100%;
  height: 100%;
  color: var(--eb-primary-soft-text);
  font-size: 9px;
  font-weight: 700;
  letter-spacing: 0.02em;
  text-transform: uppercase;
  cursor: pointer;
}

.attachment-meta {
  display: flex;
  flex: 1;
  flex-direction: column;
  gap: 2px;
  min-width: 0;
}

.attachment-name {
  overflow: hidden;
  color: var(--eb-text);
  font-size: 12px;
  font-weight: 500;
  line-height: 1.3;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.attachment-size {
  color: var(--eb-text-tertiary);
  font-size: 10.5px;
  line-height: 1.2;
  white-space: nowrap;
}

.attachment-remove {
  flex-shrink: 0;
  margin-right: -4px;
  color: var(--eb-text-tertiary);
}

.attachment-remove:hover {
  color: var(--eb-error);
}

.attachment-add {
  border-style: dashed;
  background: color-mix(in srgb, var(--eb-surface) 70%, transparent);
  cursor: pointer;
  transition:
    border-color 0.15s ease,
    background 0.15s ease;
}

.attachment-add:hover,
.attachment-add:focus-visible {
  border-color: color-mix(in srgb, var(--eb-primary) 45%, var(--eb-border));
  background: color-mix(in srgb, var(--eb-primary) 5%, var(--eb-surface));
  outline: none;
}

.attachment-add-icon {
  display: grid;
  place-items: center;
  flex-shrink: 0;
  width: 36px;
  height: 36px;
  border-radius: 9px;
  background: var(--eb-primary-soft);
  color: var(--eb-primary-soft-text);
}

.attachment-add-text {
  display: flex;
  flex-direction: column;
  gap: 2px;
  min-width: 0;
  text-align: left;
}

.attachment-add-title {
  color: var(--eb-text);
  font-size: 12px;
  font-weight: 600;
  line-height: 1.3;
  white-space: nowrap;
}

.attachment-add-hint {
  overflow: hidden;
  color: var(--eb-text-tertiary);
  font-size: 10.5px;
  line-height: 1.3;
  text-overflow: ellipsis;
  white-space: nowrap;
}

@media (max-width: 600px) {
  .attachment-grid {
    grid-template-columns: repeat(2, minmax(0, 1fr));
  }
}

@media (max-width: 360px) {
  .attachment-grid {
    grid-template-columns: 1fr;
  }
}
</style>

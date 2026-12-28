<script setup lang="ts">
import { computed } from 'vue'
import { useI18n } from 'vue-i18n'
import { NImageGroup } from 'naive-ui'
import type { BillAttachment } from '@/mock/ledgers'
import { formatBytes } from '@/utils/format'

const props = defineProps<{
  attachments: BillAttachment[]
}>()

const emit = defineEmits<{
  preview: [attachment: BillAttachment]
}>()

const { t } = useI18n()

const imageAttachments = computed(() =>
  props.attachments.filter((item) => item.type.startsWith('image/')),
)

const fileAttachments = computed(() =>
  props.attachments.filter((item) => !item.type.startsWith('image/')),
)

function badgeOf(name: string): string {
  const ext = name.split('.').pop() ?? ''
  return (ext || 'file').slice(0, 4).toUpperCase()
}

function openFile(attachment: BillAttachment) {
  emit('preview', attachment)
}
</script>

<template>
  <n-el v-if="attachments.length > 0" class="timeline-attachments">
    <n-image-group v-if="imageAttachments.length > 0">
      <n-tooltip
        v-for="attachment in imageAttachments"
        :key="attachment.id"
        placement="top"
        :show-arrow="false"
      >
        <template #trigger>
          <n-el class="attachment-tile is-image">
            <n-image
              :src="attachment.url"
              :alt="attachment.name"
              object-fit="cover"
              class="attachment-thumb"
              :img-props="{ draggable: false }"
            />
          </n-el>
        </template>
        <n-el class="attachment-tip">
          <n-el tag="strong" class="attachment-tip-name">
            {{ attachment.name }}
          </n-el>
          <n-el tag="span" class="attachment-tip-meta">
            {{ formatBytes(attachment.size) }} · {{ t('attachments.openPreview') }}
          </n-el>
        </n-el>
      </n-tooltip>
    </n-image-group>

    <n-tooltip
      v-for="attachment in fileAttachments"
      :key="attachment.id"
      placement="top"
      :show-arrow="false"
    >
      <template #trigger>
        <n-el
          tag="a"
          :href="attachment.url"
          class="attachment-tile is-file"
          @click.prevent="openFile(attachment)"
        >
          <n-el tag="span" class="attachment-badge">
            {{ badgeOf(attachment.name) }}
          </n-el>
        </n-el>
      </template>
      <n-el class="attachment-tip">
        <n-el tag="strong" class="attachment-tip-name">
          {{ attachment.name }}
        </n-el>
        <n-el tag="span" class="attachment-tip-meta">
          {{ formatBytes(attachment.size) }} · {{ t('attachments.openPreview') }}
        </n-el>
      </n-el>
    </n-tooltip>
  </n-el>
</template>

<style scoped>
.timeline-attachments {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  gap: 7px;
  width: 100%;
}

.attachment-tile {
  display: flex;
  align-items: center;
  justify-content: center;
  width: 40px;
  height: 40px;
  padding: 0;
  overflow: hidden;
  border: 1px solid var(--eb-border);
  border-radius: 9px;
  background: var(--eb-surface-soft);
  text-decoration: none;
  cursor: pointer;
  transition:
    border-color 0.15s ease,
    box-shadow 0.15s ease;
}

.attachment-tile:hover,
.attachment-tile:focus-visible {
  border-color: color-mix(in srgb, var(--eb-primary) 45%, var(--eb-border));
  box-shadow: 0 3px 10px var(--eb-shadow);
  outline: none;
}

.attachment-tile.is-image {
  cursor: zoom-in;
}

.attachment-tile.is-file {
  border-color: transparent;
  background: var(--eb-primary-soft);
  color: var(--eb-primary-soft-text);
}

.attachment-tile.is-file:hover,
.attachment-tile.is-file:focus-visible {
  border-color: color-mix(in srgb, var(--eb-primary) 45%, var(--eb-border));
  background: color-mix(in srgb, var(--eb-primary) 14%, var(--eb-surface));
}

.attachment-thumb {
  display: block;
  width: 100%;
  height: 100%;
  overflow: hidden;
}

.attachment-thumb :deep(img) {
  display: block;
  width: 100%;
  height: 100%;
  object-fit: cover;
  -webkit-user-drag: none;
}

.attachment-badge {
  display: grid;
  place-items: center;
  width: 100%;
  height: 100%;
  font-size: 9px;
  font-weight: 700;
  letter-spacing: 0.02em;
  line-height: 1;
  text-transform: uppercase;
}

.attachment-tip {
  display: flex;
  flex-direction: column;
  gap: 2px;
  max-width: 220px;
}

.attachment-tip-name {
  overflow: hidden;
  font-size: 12px;
  font-weight: 600;
  line-height: 1.35;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.attachment-tip-meta {
  font-size: 11px;
  line-height: 1.3;
  opacity: 0.72;
}
</style>

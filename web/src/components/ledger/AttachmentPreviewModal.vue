<script setup lang="ts">
import { computed, ref, watch } from 'vue'
import { useI18n } from 'vue-i18n'
import {
  CloseIcon,
  DownloadIcon,
  OpenInNewIcon,
} from '@/components/icons'
import type { BillAttachment } from '@/mock/ledgers'
import { formatBytes } from '@/utils/format'

const props = defineProps<{
  show: boolean
  attachment: BillAttachment | null
}>()

const emit = defineEmits<{
  'update:show': [value: boolean]
}>()

const { t } = useI18n()

const textContent = ref('')
const textLoading = ref(false)
const textError = ref('')

function extOf(name: string): string {
  return (name.split('.').pop() ?? '').toLowerCase()
}

const isPdf = computed(() => {
  const attachment = props.attachment
  if (!attachment) return false
  return attachment.type === 'application/pdf' || extOf(attachment.name) === 'pdf'
})

const isText = computed(() => {
  const attachment = props.attachment
  if (!attachment) return false
  if (attachment.type.startsWith('text/')) return true
  return ['txt', 'md', 'csv', 'json', 'log', 'xml', 'yaml', 'yml', 'ini'].includes(
    extOf(attachment.name),
  )
})

const fileBadge = computed(() => {
  const attachment = props.attachment
  if (!attachment) return 'FILE'
  return (extOf(attachment.name) || 'file').slice(0, 4).toUpperCase()
})

let loadToken = 0
watch(
  () => [props.show, props.attachment?.id] as const,
  async ([show, attachmentId]) => {
    if (!show || !attachmentId || !props.attachment || !isText.value) {
      return
    }
    const token = ++loadToken
    textLoading.value = true
    textError.value = ''
    textContent.value = ''
    try {
      const response = await fetch(props.attachment.url, { credentials: 'include' })
      if (!response.ok) throw new Error('load failed')
      const content = await response.text()
      if (token !== loadToken) return
      textContent.value = content
    } catch {
      if (token !== loadToken) return
      textError.value = t('attachments.previewFailed')
    } finally {
      if (token === loadToken) textLoading.value = false
    }
  },
  { immediate: true },
)
</script>

<template>
  <n-modal
    :show="show"
    :auto-focus="false"
    :mask-closable="true"
    @update:show="emit('update:show', $event)"
  >
    <n-el v-if="attachment" class="attachment-viewer">
      <n-el class="viewer-bar">
        <n-el class="viewer-title">
          <n-el tag="span" class="viewer-name">{{ attachment.name }}</n-el>
          <n-el tag="span" class="viewer-size">
            {{ formatBytes(attachment.size) }}
          </n-el>
        </n-el>
        <n-space :size="4" :wrap="false" align="center">
          <n-tooltip>
            <template #trigger>
              <n-button
                tag="a"
                :href="attachment.url"
                target="_blank"
                rel="noopener"
                quaternary
                circle
                size="small"
                text-color="#ffffff"
                :aria-label="t('attachments.openNewTab')"
              >
                <template #icon><OpenInNewIcon :size="17" /></template>
              </n-button>
            </template>
            {{ t('attachments.openNewTab') }}
          </n-tooltip>
          <n-tooltip>
            <template #trigger>
              <n-button
                tag="a"
                :href="attachment.url"
                :download="attachment.name"
                quaternary
                circle
                size="small"
                text-color="#ffffff"
                :aria-label="t('attachments.download')"
              >
                <template #icon><DownloadIcon :size="17" /></template>
              </n-button>
            </template>
            {{ t('attachments.download') }}
          </n-tooltip>
          <n-tooltip>
            <template #trigger>
              <n-button
                quaternary
                circle
                size="small"
                text-color="#ffffff"
                :aria-label="t('common.close')"
                @click="emit('update:show', false)"
              >
                <template #icon><CloseIcon :size="18" /></template>
              </n-button>
            </template>
            {{ t('common.close') }}
          </n-tooltip>
        </n-space>
      </n-el>

      <n-el class="viewer-body">
        <n-el v-if="isPdf" class="viewer-pdf-wrap">
          <iframe
            :src="attachment.url"
            class="viewer-pdf"
            :title="attachment.name"
          />
        </n-el>
        <n-el v-else-if="isText" class="viewer-text-wrap">
          <n-spin v-if="textLoading" size="large" />
          <n-alert v-else-if="textError" type="error" :bordered="false">
            {{ textError }}
          </n-alert>
          <n-el tag="pre" v-else class="viewer-text">{{ textContent }}</n-el>
        </n-el>
        <n-el v-else class="viewer-fallback">
          <n-el class="viewer-badge">{{ fileBadge }}</n-el>
          <n-el tag="strong" class="viewer-fallback-name">
            {{ attachment.name }}
          </n-el>
          <n-text class="viewer-fallback-hint">
            {{ t('attachments.noPreviewHint') }}
          </n-text>
          <n-space :size="10">
            <n-button
              tag="a"
              :href="attachment.url"
              target="_blank"
              rel="noopener"
              quaternary
              text-color="#ffffff"
            >
              <template #icon><OpenInNewIcon :size="16" /></template>
              {{ t('attachments.openNewTab') }}
            </n-button>
            <n-button
              tag="a"
              :href="attachment.url"
              :download="attachment.name"
              type="primary"
            >
              <template #icon><DownloadIcon :size="16" /></template>
              {{ t('attachments.download') }}
            </n-button>
          </n-space>
        </n-el>
      </n-el>
    </n-el>
  </n-modal>
</template>

<style scoped>
.attachment-viewer {
  display: flex;
  flex-direction: column;
  width: min(1100px, calc(100vw - 32px));
  height: min(82vh, 800px);
  overflow: hidden;
  border-radius: 12px;
  background: #0f172a;
  color: #e2e8f0;
  box-shadow: 0 20px 60px rgb(0 0 0 / 45%);
}

.viewer-bar {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 12px;
  flex-shrink: 0;
  padding: 10px 12px 10px 18px;
  border-bottom: 1px solid rgb(255 255 255 / 12%);
  background: #0f172a;
}

.viewer-title {
  display: flex;
  align-items: baseline;
  gap: 10px;
  min-width: 0;
}

.viewer-name {
  overflow: hidden;
  font-size: 14px;
  font-weight: 600;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.viewer-size {
  flex-shrink: 0;
  color: #94a3b8;
  font-size: 12px;
  font-variant-numeric: tabular-nums;
}

.viewer-body {
  position: relative;
  display: flex;
  flex: 1;
  min-height: 0;
  background: #020617;
}

.viewer-pdf-wrap {
  flex: 1;
  min-height: 0;
}

.viewer-pdf {
  width: 100%;
  height: 100%;
  border: none;
  background: #ffffff;
}

.viewer-text-wrap {
  display: flex;
  flex: 1;
  min-height: 0;
  overflow: auto;
  padding: 18px 20px;
}

.viewer-text {
  width: 100%;
  margin: 0;
  color: #e2e8f0;
  font-family: ui-monospace, SFMono-Regular, Menlo, Consolas, monospace;
  font-size: 13px;
  line-height: 1.65;
  white-space: pre-wrap;
  word-break: break-word;
}

.viewer-fallback {
  display: flex;
  flex: 1;
  flex-direction: column;
  align-items: center;
  justify-content: center;
  gap: 10px;
  padding: 24px;
  text-align: center;
}

.viewer-badge {
  display: grid;
  place-items: center;
  width: 64px;
  height: 64px;
  border-radius: 16px;
  background: rgb(255 255 255 / 10%);
  color: #e2e8f0;
  font-size: 15px;
  font-weight: 700;
}

.viewer-fallback-name {
  font-size: 15px;
  word-break: break-all;
}

.viewer-fallback-hint {
  color: #94a3b8;
  font-size: 13px;
}
</style>

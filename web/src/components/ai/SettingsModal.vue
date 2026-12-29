<script setup lang="ts">
import { useI18n } from 'vue-i18n'
import HintTip from './HintTip.vue'

const props = withDefaults(
  defineProps<{
    show: boolean
    title: string
    hint?: string
    width?: string
    error?: string
    submitting?: boolean
    submitLabel: string
  }>(),
  {
    hint: '',
    width: '720px',
    error: '',
    submitting: false,
  },
)

const emit = defineEmits<{
  'update:show': [value: boolean]
  submit: []
}>()

const { t } = useI18n()

function requestClose() {
  if (!props.submitting) emit('update:show', false)
}

function handleShowChange(value: boolean) {
  if (!value && props.submitting) return
  emit('update:show', value)
}
</script>

<template>
  <n-modal
    :show="show"
    preset="card"
    :style="{
      width: `min(${width}, calc(100vw - 32px))`,
      maxHeight: 'calc(100vh - 32px)',
    }"
    :header-style="{ flexShrink: 0, paddingBottom: '10px' }"
    :content-style="{
      flex: '1 1 auto',
      minHeight: '0',
      overflowY: 'auto',
      paddingTop: '4px',
      paddingBottom: '16px',
    }"
    :footer-style="{
      flexShrink: 0,
      paddingTop: '14px',
      borderTop: '1px solid var(--eb-border)',
    }"
    :mask-closable="!submitting"
    :close-on-esc="!submitting"
    :closable="!submitting"
    @update:show="handleShowChange"
  >
    <template #header>
      <n-el class="modal-head">
        <n-el class="modal-title">
          <n-el tag="span">{{ title }}</n-el>
          <HintTip v-if="hint" :text="hint" />
        </n-el>
        <n-el v-if="$slots.subtitle" class="modal-sub">
          <slot name="subtitle" />
        </n-el>
      </n-el>
    </template>
    <template #header-extra>
      <slot name="header-extra" />
    </template>

    <slot />

    <template #footer>
      <n-el class="modal-foot">
        <n-alert v-if="error" type="error" :bordered="false" class="foot-alert">
          {{ error }}
        </n-alert>
        <n-el class="foot-actions">
          <n-space :size="12">
            <n-button :disabled="submitting" @click="requestClose">
              {{ t('common.cancel') }}
            </n-button>
            <n-button
              type="primary"
              :loading="submitting"
              @click="emit('submit')"
            >
              {{ submitLabel }}
            </n-button>
          </n-space>
        </n-el>
      </n-el>
    </template>
  </n-modal>
</template>

<style scoped>
.modal-head {
  display: flex;
  flex-direction: column;
  gap: 4px;
  min-width: 0;
}

.modal-title {
  display: flex;
  align-items: center;
  gap: 6px;
  min-width: 0;
  color: var(--eb-text);
  font-size: 16px;
  font-weight: 600;
  line-height: 1.4;
}

.modal-sub {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  gap: 6px;
  color: var(--eb-text-secondary);
  font-size: 12px;
  font-weight: 400;
  line-height: 1.5;
}

.modal-foot {
  display: flex;
  flex-direction: column;
  gap: 10px;
  width: 100%;
}

.foot-alert {
  max-height: 120px;
  overflow-y: auto;
}

.foot-actions {
  display: flex;
  justify-content: flex-end;
}
</style>

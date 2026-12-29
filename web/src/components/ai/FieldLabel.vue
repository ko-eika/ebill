<script setup lang="ts">
import HintTip from './HintTip.vue'

defineProps<{
  label: string
  hint?: string
  required?: boolean
}>()
</script>

<template>
  <n-el class="field-label">
    <n-el class="field-label-mark" :class="{ 'is-required': required }" aria-hidden="true">
      *
    </n-el>
    <n-el tag="span" class="field-label-text">{{ label }}</n-el>
    <HintTip v-if="hint" :text="hint" />
  </n-el>
</template>

<style scoped>
.field-label {
  display: inline-flex;
  align-items: center;
  gap: 3px;
  min-width: 0;
}

/* 无论是否必填都保留星号占位，保证所有字段的标签文字左缘对齐 */
.field-label-mark {
  flex-shrink: 0;
  width: 7px;
  color: var(--eb-error);
  font-weight: 600;
  line-height: 1;
  visibility: hidden;
}

.field-label-mark.is-required {
  visibility: visible;
}

.field-label-text {
  min-width: 0;
}
</style>

<script setup lang="ts">
import { InfoIcon } from '@/components/icons'

defineProps<{
  text: string
}>()
</script>

<template>
  <n-tooltip trigger="hover" placement="top" :style="{ maxWidth: '300px' }">
    <template #trigger>
      <n-el class="hint-tip" tabindex="0" :aria-label="text">
        <InfoIcon :size="14" />
      </n-el>
    </template>
    <n-el class="hint-tip-text">{{ text }}</n-el>
  </n-tooltip>
</template>

<style scoped>
.hint-tip {
  display: inline-flex;
  align-items: center;
  justify-content: center;
  flex-shrink: 0;
  color: var(--eb-text-tertiary);
  line-height: 1;
  cursor: help;
  transition: color 0.15s ease;
}

.hint-tip:hover,
.hint-tip:focus-visible {
  color: var(--eb-text-secondary);
  outline: none;
}

.hint-tip-text {
  display: block;
  max-width: 280px;
  white-space: normal;
  font-size: 12px;
  line-height: 1.6;
}
</style>

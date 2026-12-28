<script setup lang="ts">
import { computed, watch } from 'vue'
import { getCategoryIcon } from '@/components/categoryIcons'
import { loadTablerIcons } from '@/components/tablerCatalog'

const props = withDefaults(
  defineProps<{
    icon?: string
    color: string
    size?: number
  }>(),
  { icon: '', size: 22 },
)

const iconComp = computed(() => getCategoryIcon(props.icon))

// 兼容从全量 Tabler 图标中选择的新图标 key：按需懒加载完整图标集合
watch(
  () => props.icon,
  (icon) => {
    if (icon && !getCategoryIcon(icon)) {
      void loadTablerIcons().catch(() => {})
    }
  },
  { immediate: true },
)
const markStyle = computed(() => ({
  '--cat-color': props.color,
  width: `${props.size}px`,
  height: `${props.size}px`,
}))
</script>

<template>
  <n-el
    class="cat-mark"
    :class="{ 'is-color-only': !iconComp }"
    :style="markStyle"
  >
    <component
      :is="iconComp"
      v-if="iconComp"
      :size="Math.round(props.size * 0.62)"
    />
  </n-el>
</template>

<style scoped>
.cat-mark {
  display: inline-grid;
  place-items: center;
  flex-shrink: 0;
  border-radius: 30%;
  background: color-mix(in srgb, var(--cat-color) 18%, var(--eb-surface));
  color: color-mix(in srgb, var(--cat-color) 76%, var(--eb-text));
  line-height: 1;
}

.cat-mark.is-color-only {
  background: var(--cat-color);
}
</style>

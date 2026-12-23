import { shallowRef, type Component } from 'vue'

export type TablerIconMap = Record<string, Component>

export const tablerIconMap = shallowRef<TablerIconMap | null>(null)

let loadPromise: Promise<TablerIconMap> | null = null

/** 按需加载完整的 @vicons/tabler 图标集合（仅打开全量图标选择器或遇到动态图标时才加载） */
export function loadTablerIcons(): Promise<TablerIconMap> {
  if (tablerIconMap.value) return Promise.resolve(tablerIconMap.value)
  if (!loadPromise) {
    loadPromise = import('@vicons/tabler')
      .then((mod) => {
        const map: TablerIconMap = {}
        for (const [key, value] of Object.entries(mod)) {
          if (key === 'default' || key === '__esModule') continue
          if (typeof value !== 'object' && typeof value !== 'function') continue
          map[key] = value as Component
        }
        tablerIconMap.value = map
        return map
      })
      .catch((error) => {
        loadPromise = null
        throw error
      })
  }
  return loadPromise
}

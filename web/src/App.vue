<script setup lang="ts">
import { computed } from 'vue'
import { dateEnUS, dateZhCN, darkTheme, enUS, zhCN } from 'naive-ui'
import { useAppStore } from '@/stores/app'
import { themeOverridesFor } from '@/theme'

const app = useAppStore()

// 主题覆盖随所选主题色与深浅模式变化（见 src/theme.ts）
const themeOverrides = computed(() => themeOverridesFor(app.color, app.isDark))
</script>

<template>
  <!--
    全局 Provider 层级：
    NConfigProvider  — 语言（中/英跟随 appStore.locale）+ 深浅主题（暗色时注入 darkTheme）
                        + 主题色覆盖（theme.ts，随所选颜色响应式变化）
    NMessageProvider — useMessage（轻提示）
    NDialogProvider  — useDialog（确认对话框）
    NNotificationProvider — useNotification（通知）
    组件由 unplugin-vue-components + NaiveUiResolver 按需自动引入，无需手动 import
  -->
  <n-config-provider
    :locale="app.isZh ? zhCN : enUS"
    :date-locale="app.isZh ? dateZhCN : dateEnUS"
    :theme="app.isDark ? darkTheme : null"
    :theme-overrides="themeOverrides"
  >
    <n-message-provider>
      <n-dialog-provider>
        <n-notification-provider>
          <router-view />
        </n-notification-provider>
      </n-dialog-provider>
    </n-message-provider>
  </n-config-provider>
</template>

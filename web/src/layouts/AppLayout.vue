<script setup lang="ts">
import { computed, ref, watch } from 'vue'
import { useI18n } from 'vue-i18n'
import { useRoute } from 'vue-router'
import AppSidebar from '@/components/AppSidebar.vue'
import { MenuIcon } from '@/components/icons'
import { useAppStore } from '@/stores/app'

const { t } = useI18n()
const app = useAppStore()
const route = useRoute()

const drawerOpen = ref(false)

const pageTitle = computed(
  () => t((route.meta.title as string | undefined) ?? 'title.ledgers'),
)

watch(
  () => route.fullPath,
  () => {
    drawerOpen.value = false
  },
)
</script>

<template>
  <n-el class="app-shell" :class="{ 'is-collapsed': app.collapsed }">
    <n-el tag="aside" class="app-sidebar">
      <app-sidebar
        :collapsed="app.collapsed"
        @toggle="app.setCollapsed(!app.collapsed)"
      />
    </n-el>

    <n-el tag="main" class="app-main">
      <!-- 移动端顶栏：桌面隐藏（各页面自带页头） -->
      <n-el tag="header" class="mobile-topbar">
        <n-button
          quaternary
          circle
          :aria-label="t('layout.openNav')"
          @click="drawerOpen = true"
        >
          <template #icon>
            <MenuIcon :size="18" />
          </template>
        </n-button>
        <n-el tag="h1">{{ pageTitle }}</n-el>
      </n-el>

      <router-view />
    </n-el>

    <n-drawer v-model:show="drawerOpen" placement="left" :width="288">
      <n-drawer-content
        closable
        body-content-style="padding: 4px 8px 12px 12px;"
      >
        <template #header>
          <n-el class="drawer-brand">
            <n-el tag="span" class="brand-mark" aria-hidden="true">
              <svg
                viewBox="0 0 64 64"
                xmlns="http://www.w3.org/2000/svg"
                fill="none"
              >
                <path
                  d="M22.5 20.5h19M22.5 32h15M22.5 43.5h19M22.5 20.5v23"
                  stroke="currentColor"
                  stroke-width="7.5"
                  stroke-linecap="round"
                />
              </svg>
            </n-el>
            <n-el tag="span">{{ t('title.fallback') }}</n-el>
          </n-el>
        </template>
        <app-sidebar :show-brand="false" :show-toggle="false" />
      </n-drawer-content>
    </n-drawer>
  </n-el>
</template>

<style scoped>
.app-shell {
  display: grid;
  grid-template-columns: auto minmax(0, 1fr);
  height: 100vh;
  height: 100dvh;
  background: var(--eb-bg);
}

.app-sidebar {
  width: 248px;
  overflow: hidden;
  background: var(--eb-surface);
  border-right: 1px solid var(--eb-border);
  transition: width 0.25s ease;
}

.app-shell.is-collapsed .app-sidebar {
  width: 64px;
}

.app-main {
  min-width: 0;
  padding: 24px;
  overflow-y: auto;
}

.mobile-topbar {
  display: none;
  align-items: center;
  gap: 10px;
  margin: 0 0 8px;
}

.mobile-topbar h1 {
  margin: 0;
  overflow: hidden;
  font-size: 16px;
  font-weight: 600;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.drawer-brand {
  display: flex;
  align-items: center;
  gap: 10px;
  font-size: 15px;
  font-weight: 600;
}

.drawer-brand .brand-mark {
  display: grid;
  place-items: center;
  width: 32px;
  height: 32px;
  border-radius: 10px;
  background: var(--eb-brand-gradient);
  color: #fff;
}

.drawer-brand .brand-mark svg {
  width: 62%;
  height: 62%;
}

@media (max-width: 768px) {
  .app-shell {
    grid-template-columns: minmax(0, 1fr);
  }

  .app-sidebar {
    display: none;
  }

  .app-main {
    padding: 16px;
  }

  .mobile-topbar {
    display: flex;
  }
}

@media (max-width: 480px) {
  .app-main {
    padding: 12px;
  }
}
</style>

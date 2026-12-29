import { watch } from 'vue'
import { createRouter, createWebHistory } from 'vue-router'
import i18n from '@/i18n'
import { useAuthStore } from '@/stores/auth'

const router = createRouter({
  // vue-router 读取 index.html 里的 `<base href>`（后端按 BASE_PATH 注入），
  // 同一构建产物可挂在根路径或任意子路径下。
  history: createWebHistory(),
  routes: [
    {
      path: '/login',
      name: 'login',
      component: () => import('@/views/AuthView.vue'),
      meta: { guestOnly: true, title: 'title.login' },
    },
    {
      path: '/',
      component: () => import('@/layouts/AppLayout.vue'),
      meta: { requiresAuth: true },
      children: [
        {
          path: '',
          name: 'ledgers',
          component: () => import('@/views/LedgersView.vue'),
          meta: { title: 'title.ledgers' },
        },
        {
          path: 'ledgers/:id',
          component: () => import('@/views/ledger/LedgerDetailView.vue'),
          meta: { title: 'title.ledgers' },
          children: [
            {
              path: '',
              name: 'ledger-bills',
              component: () => import('@/views/ledger/LedgerBillsTab.vue'),
            },
            {
              path: 'settlements',
              name: 'ledger-settlements',
              component: () => import('@/views/ledger/LedgerSettlementsTab.vue'),
            },
            {
              path: 'categories',
              name: 'ledger-categories',
              component: () => import('@/views/ledger/LedgerCategoriesTab.vue'),
            },
            {
              path: 'attachments',
              name: 'ledger-attachments',
              component: () => import('@/views/ledger/LedgerAttachmentsTab.vue'),
            },
          ],
        },
        {
          path: 'ai',
          redirect: '/ai/assistant',
        },
        {
          path: 'ai/assistant',
          name: 'ai-assistant',
          component: () => import('@/views/AiAssistantView.vue'),
          meta: { title: 'title.aiAssistant' },
        },
        {
          path: 'ai/models',
          name: 'ai-models',
          component: () => import('@/views/AiModelsView.vue'),
          meta: { title: 'title.aiModels' },
        },
        {
          path: 'users',
          name: 'users',
          component: () => import('@/views/UsersView.vue'),
          meta: { title: 'title.users', requiresAdmin: true },
        },
      ],
    },
    {
      path: '/:pathMatch(.*)*',
      redirect: '/',
    },
  ],
})

router.beforeEach(async (to) => {
  const auth = useAuthStore()
  await auth.ensureInitialized()

  if (to.meta.requiresAuth && !auth.isAuthenticated) {
    return {
      name: 'login',
      query: to.fullPath === '/' ? undefined : { redirect: to.fullPath },
    }
  }

  if (to.meta.requiresAdmin && !auth.isAdmin) {
    return { name: 'ledgers' }
  }

  if (to.meta.guestOnly && auth.isAuthenticated) {
    return { name: 'ledgers' }
  }
})

// 按当前路由 + 语言计算文档标题
function applyDocumentTitle() {
  const route = router.currentRoute.value
  const titleKey = route.meta.title as string | undefined
  document.title = titleKey
    ? `${i18n.global.t(titleKey)} · EikaBill`
    : i18n.global.t('title.fallback')
}

router.afterEach(applyDocumentTitle)

// 切换语言时（路由未变）同步刷新标题
watch(i18n.global.locale, applyDocumentTitle)

export default router

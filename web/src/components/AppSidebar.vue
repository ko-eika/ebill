<script setup lang="ts">
import { computed, h, ref, type VNodeChild } from 'vue'
import { useI18n } from 'vue-i18n'
import { useRoute, useRouter } from 'vue-router'
// 运行时在 render 函数里用到的组件（NAvatar）与 hooks / 类型需手动导入
import { NAvatar, useMessage, type DropdownOption, type MenuOption } from 'naive-ui'
import { useAppStore, type ThemeMode } from '@/stores/app'
import { useAuthStore } from '@/stores/auth'
import {
  THEME_COLORS,
  normalizeHexColor,
  themeColorSwatch,
  contrastTextFor,
  type ThemeColorKey,
} from '@/theme'
import ProfileModal from './ProfileModal.vue'
import {
  BookIcon,
  CaretDownIcon,
  ChevronLeftIcon,
  CpuIcon,
  GlobeIcon,
  LogOutIcon,
  MoonIcon,
  PaletteIcon,
  SparklesIcon,
  UsersIcon,
} from './icons'

const props = withDefaults(
  defineProps<{
    /** 收起态（桌面侧栏使用；移动端抽屉恒为展开） */
    collapsed?: boolean
    /** 是否显示 LOGO 处的收起/展开按钮（抽屉内不需要） */
    showToggle?: boolean
    /** 是否显示 LOGO 行（抽屉已在 header 里显示品牌） */
    showBrand?: boolean
  }>(),
  { collapsed: false, showToggle: true, showBrand: true },
)

const emit = defineEmits<{ toggle: [] }>()

/** 品牌字标（几何 E，与 public/logo.svg 同源），LOGO 图标与抽屉品牌区复用 */
const BrandMark = () =>
  h(
    'svg',
    {
      viewBox: '0 0 64 64',
      xmlns: 'http://www.w3.org/2000/svg',
      fill: 'none',
      'aria-hidden': 'true',
    },
    [
      h('path', {
        d: 'M22.5 20.5h19M22.5 32h15M22.5 43.5h19M22.5 20.5v23',
        stroke: 'currentColor',
        'stroke-width': 7.5,
        'stroke-linecap': 'round',
      }),
    ],
  )

const { t } = useI18n()
const auth = useAuthStore()
const app = useAppStore()
const route = useRoute()
const router = useRouter()
const message = useMessage()

/** 「修改个人信息」弹窗（点击用户面板顶部账号卡片打开） */
const showProfile = ref(false)

/** 自定义主题配色弹窗 */
const showCustomColor = ref(false)
const customDraft = ref<string | null>('#2563eb')
const customSwatches = Object.values(THEME_COLORS).map((item) => item.primary)
const customDraftNormalized = computed(() =>
  normalizeHexColor(customDraft.value) ?? '',
)

function openCustomColor() {
  customDraft.value = themeColorSwatch(app.color)
  showCustomColor.value = true
}

function applyCustomColor() {
  const hex = normalizeHexColor(customDraft.value)
  if (!hex) {
    message.warning(t('appearance.customColorInvalid'))
    return
  }
  app.setColor(hex)
  showCustomColor.value = false
}

const initial = computed(() => auth.displayName.slice(0, 1).toUpperCase())
const roleLabel = computed(() =>
  auth.isAdmin ? t('layout.roleAdmin') : t('layout.roleUser'),
)

const activeKey = computed(() => {
  if (route.path.startsWith('/users')) return 'users'
  if (route.path.startsWith('/ai/models')) return 'ai-models'
  if (route.path.startsWith('/ai')) return 'assistant'
  return 'ledgers'
})

const menuOptions = computed<MenuOption[]>(() => {
  const options: MenuOption[] = [
    { key: 'ledgers', label: t('nav.ledgers'), icon: () => h(BookIcon) },
    {
      key: 'assistant',
      label: t('nav.assistant'),
      icon: () => h(SparklesIcon),
    },
    { key: 'ai-models', label: t('nav.aiModels'), icon: () => h(CpuIcon) },
  ]
  if (auth.isAdmin) {
    options.push({ type: 'divider', key: 'divider-users' })
    options.push({
      key: 'users',
      label: t('nav.users'),
      icon: () => h(UsersIcon),
    })
  }
  return options
})

function onMenuSelect(key: string | number) {
  if (key === 'users') {
    void router.push('/users')
  } else if (key === 'assistant') {
    void router.push('/ai/assistant')
  } else if (key === 'ai-models') {
    void router.push('/ai/models')
  } else if (key === 'ledgers') {
    void router.push('/')
  }
}

// ---------- 外观设置：界面语言 / 主题模式 / 主题配色 ----------
// 注意：naive 下拉项的 `show: false` 是“不渲染该项”，没有选中态语义；
// 选中项用「行尾」勾标表示（不用前缀 icon 槽：前缀有图标 / 色块时勾标会把文字挤偏）
function optionLabel(text: string, selected: boolean) {
  return () =>
    h('div', { class: 'appearance-option' }, [
      h('span', { class: 'appearance-option-label' }, text),
      selected
        ? h('span', { class: 'appearance-option-check', 'aria-hidden': 'true' }, '✓')
        : null,
    ])
}
function colorIcon(color: ThemeColorKey | string): VNodeChild {
  return h('span', { class: 'appearance-color-icon' }, [
    h('span', {
      class: 'appearance-color-swatch',
      style: `background:${themeColorSwatch(color)}`,
    }),
  ])
}

// ---------- 用户区：账号卡片 + 界面语言 / 主题模式 / 主题配色（二级子菜单）+ 退出 ----------
const userOptions = computed<DropdownOption[]>(() => {
  // 子菜单顺序：系统默认、深色模式、浅色模式
  const modeKeys: ThemeMode[] = ['auto', 'dark', 'light']
  const colorKeys = Object.keys(THEME_COLORS) as ThemeColorKey[]
  return [
    {
      key: 'user-info',
      // 点击账号卡片 → 打开「修改个人信息」弹窗（见 handleUserSelect）
      // 必须用函数形式：naive 的 render() 只处理 function/string/number，
      // 直接传 VNode 实例会被静默丢弃（选项渲染为空）
      label: () =>
        h('div', { class: 'user-dropdown-card' }, [
          h(NAvatar, {
            round: true,
            size: 36,
            class: 'user-dropdown-avatar',
          }, () => initial.value),
          h('div', { class: 'user-dropdown-meta' }, [
            h('div', { class: 'user-dropdown-name' }, auth.displayName),
            h('div', { class: 'user-dropdown-role' }, roleLabel.value),
          ]),
        ]),
    },
    { type: 'divider' },
    // 界面语言 / 主题模式 / 主题配色做成二级：悬浮行尾「›」向右展开子菜单
    {
      key: 'locale',
      label: t('appearance.language'),
      icon: () => h(GlobeIcon),
      children: [
        {
          key: 'locale:zh-CN',
          label: optionLabel(t('appearance.localeZh'), app.locale === 'zh-CN'),
        },
        {
          key: 'locale:en',
          label: optionLabel(t('appearance.localeEn'), app.locale === 'en'),
        },
      ],
    },
    {
      key: 'mode',
      label: t('appearance.mode'),
      icon: () => h(MoonIcon),
      children: modeKeys.map((m) => ({
        key: `mode:${m}`,
        label: optionLabel(
          t(`appearance.mode${m[0].toUpperCase()}${m.slice(1)}`),
          app.mode === m,
        ),
      })),
    },
    {
      key: 'color',
      label: t('appearance.color'),
      icon: () => h(PaletteIcon),
      children: [
        ...colorKeys.map((key) => ({
          key: `color:${key}`,
          label: optionLabel(
            t(`appearance.color${key[0].toUpperCase()}${key.slice(1)}`),
            app.color === key,
          ),
          icon: () => colorIcon(key),
        })),
        {
          key: 'color:custom',
          label: optionLabel(t('appearance.colorCustom'), app.isCustomColor),
          icon: () => colorIcon(app.color),
        },
      ],
    },
    { type: 'divider' },
    { key: 'logout', label: t('layout.logout'), icon: () => h(LogOutIcon) },
  ]
})

async function handleUserSelect(key: string | number) {
  const [group, value] = String(key).split(':')
  if (group === 'mode') {
    app.setMode(value as ThemeMode)
  } else if (group === 'color') {
    if (value === 'custom') {
      openCustomColor()
    } else {
      app.setColor(value as ThemeColorKey)
    }
  } else if (group === 'locale') {
    app.setLocale(value as 'zh-CN' | 'en')
  } else if (key === 'user-info') {
    // 点击账号卡片 → 打开「修改个人信息」弹窗
    showProfile.value = true
  } else if (key === 'logout') {
    await auth.logout()
    message.success(t('layout.loggedOut'))
    await router.replace({ name: 'login' })
  }
}
</script>

<template>
  <n-el class="sidebar-body" :class="{ 'is-collapsed': collapsed }">
    <n-el v-if="showBrand" class="sidebar-logo">
      <!-- LOGO 图标本身即收起 / 展开触发器：悬浮时 E 字标淡出、按当前状态
           淡入箭头（展开态 = 左箭头「收起」，收起态 = 右箭头「展开」），离开恢复 LOGO -->
      <n-tooltip v-if="showToggle" trigger="hover" placement="right">
        <template #trigger>
          <n-button
            class="brand-toggle"
            quaternary
            circle
            :class="{ 'is-collapsed': collapsed }"
            :aria-label="collapsed ? t('layout.expand') : t('layout.collapse')"
            @click="emit('toggle')"
          >
            <BrandMark class="brand-toggle-svg" />
            <ChevronLeftIcon class="brand-toggle-chevron" :size="18" />
          </n-button>
        </template>
        {{ collapsed ? t('layout.expand') : t('layout.collapse') }}
      </n-tooltip>
      <n-el tag="span" v-else class="brand-toggle" aria-hidden="true">
        <BrandMark class="brand-toggle-svg" />
      </n-el>
      <n-el class="brand-text">
        <n-el tag="strong">EikaBill</n-el>
        <n-el tag="span">{{ t('app') }}</n-el>
      </n-el>
    </n-el>

    <n-menu
      class="sidebar-menu"
      :options="menuOptions"
      :value="activeKey"
      :collapsed="collapsed"
      :collapsed-width="48"
      :collapsed-icon-size="20"
      :indent="20"
      @update:value="onMenuSelect"
    />

    <!-- 底部唯一入口：用户。点击弹出面板，内含账号卡片 + 界面语言 / 主题模式 / 主题配色 + 退出 -->
    <n-el class="sidebar-footer">
      <n-dropdown
        trigger="click"
        class="user-menu"
        :options="userOptions"
        :placement="collapsed ? 'right-start' : 'bottom-start'"
        @select="handleUserSelect"
      >
        <n-button v-if="!collapsed" quaternary block class="footer-btn">
          <n-avatar round size="small" class="footer-avatar">{{
            initial
          }}</n-avatar>
          <n-el tag="span" class="footer-label">{{ auth.displayName }}</n-el>
          <CaretDownIcon class="footer-caret" :size="12" />
        </n-button>
        <n-tooltip v-else trigger="hover">
          <template #trigger>
            <n-avatar round :size="34" class="footer-avatar" :aria-label="auth.displayName">
              {{ initial }}
            </n-avatar>
          </template>
          {{ auth.displayName }}
        </n-tooltip>
      </n-dropdown>
    </n-el>

    <!-- 点击账号卡片后弹出的「修改个人信息」弹窗 -->
    <ProfileModal v-model:show="showProfile" />

    <!-- 自定义主题配色 -->
    <n-modal
      v-model:show="showCustomColor"
      preset="card"
      :title="t('appearance.customColorTitle')"
      :style="{ width: 'min(400px, calc(100vw - 32px))' }"
    >
      <n-el class="custom-theme-color">
        <n-text depth="3" class="custom-theme-hint">
          {{ t('appearance.customColorHint') }}
        </n-text>
        <n-color-picker
          v-model:value="customDraft"
          :show-alpha="false"
          :modes="['hex']"
          :swatches="customSwatches"
        />
        <n-el class="custom-theme-preview">
          <n-el
            class="custom-theme-preview-swatch"
            :style="{
              background: customDraftNormalized || '#2563eb',
              color: contrastTextFor(customDraftNormalized || '#2563eb'),
              textShadow: 'none',
            }"
          >
            Aa
          </n-el>
          <n-el class="custom-theme-preview-meta">
            <n-el tag="strong">{{ customDraftNormalized || '—' }}</n-el>
            <n-el tag="span">{{ t('appearance.customColorPreview') }}</n-el>
          </n-el>
        </n-el>
      </n-el>
      <template #footer>
        <n-space justify="end" :size="12">
          <n-button @click="showCustomColor = false">
            {{ t('common.cancel') }}
          </n-button>
          <n-button
            type="primary"
            :disabled="!customDraftNormalized"
            @click="applyCustomColor"
          >
            {{ t('appearance.applyColor') }}
          </n-button>
        </n-space>
      </template>
    </n-modal>
  </n-el>
</template>

<style scoped>
.sidebar-body {
  display: flex;
  flex-direction: column;
  gap: 10px;
  height: 100%;
  padding: 14px 12px 12px;
  transition: padding 0.25s ease;
}

.sidebar-body.is-collapsed {
  padding: 14px 8px 12px;
}

.sidebar-logo {
  display: flex;
  align-items: center;
  padding: 4px 6px 0;
}

.is-collapsed .sidebar-logo {
  justify-content: center;
  padding: 4px 0 0;
}

/* LOGO 图标（收起 / 展开触发器）：E 字标与箭头共享同一格，悬浮时交叉淡入淡出 */
.brand-toggle {
  display: grid;
  place-items: center;
  width: 38px;
  height: 38px;
  padding: 0;
  border: none;
  border-radius: 12px;
  background: var(--eb-brand-gradient);
  color: #fff;
  flex-shrink: 0;
}

button.brand-toggle {
  cursor: pointer;
}

.brand-toggle > *,
.brand-toggle :deep(.n-button__content) > * {
  grid-area: 1 / 1;
}

/* n-button 会额外包一层 .n-button__content，让它继续按 1×1 网格叠放字标与箭头 */
.brand-toggle :deep(.n-button__content) {
  display: grid;
  place-items: center;
  width: 100%;
  height: 100%;
  margin: 0;
}

.brand-toggle-svg {
  width: 62%;
  height: 62%;
  transition: opacity 0.15s ease;
}

.brand-toggle-chevron {
  pointer-events: none;
  opacity: 0;
  transition:
    opacity 0.15s ease,
    transform 0.25s ease;
}

.brand-toggle:hover .brand-toggle-svg,
.brand-toggle:focus-visible .brand-toggle-svg {
  opacity: 0;
}

.brand-toggle:hover .brand-toggle-chevron,
.brand-toggle:focus-visible .brand-toggle-chevron {
  opacity: 1;
}

/* 收起态箭头旋转 180° 指向右（「展开」），展开态保持左箭头（「收起」） */
.brand-toggle.is-collapsed .brand-toggle-chevron {
  transform: rotate(180deg);
}

/* 间距走 margin（而非父级 gap）：收起时连 margin 一起收到 0，
   文字才真正不占位，LOGO 图标才能在 48px 轨道内居中 */
.brand-text {
  display: flex;
  flex-direction: column;
  min-width: 0;
  max-width: 160px;
  margin-left: 10px;
  line-height: 1.2;
  white-space: nowrap;
  overflow: hidden;
  transition:
    opacity 0.18s ease,
    visibility 0.18s,
    max-width 0.25s ease,
    margin 0.25s ease;
}

.brand-text strong {
  font-size: 16px;
  letter-spacing: -0.01em;
}

.brand-text span {
  font-size: 11px;
  color: var(--eb-text-secondary);
}

.is-collapsed .brand-text {
  opacity: 0;
  visibility: hidden;
  max-width: 0;
  margin-left: 0;
}

.sidebar-menu {
  flex: 1;
  min-height: 0;
  overflow-y: auto;
}

.sidebar-footer {
  display: flex;
  flex-direction: column;
  gap: 4px;
}

.is-collapsed .sidebar-footer {
  align-items: center;
}

/* NButton 内容区（n-button__content）撑满剩余宽度：
   图标在左、标签居中撑开、caret 靠右（naive 默认是内容整体居中） */
.footer-btn :deep(.n-button__content) {
  display: flex;
  flex: 1;
  align-items: center;
  justify-content: space-between;
  gap: 8px;
  min-width: 0;
}

.footer-label {
  flex: 1;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
  /* .n-button 基样 text-align: center 会继承下来，这里显式左对齐 */
  text-align: left;
}

.footer-avatar {
  flex-shrink: 0;
}

.footer-caret {
  flex-shrink: 0;
  color: var(--eb-text-tertiary);
}

/* 自定义主题配色弹窗 */
.custom-theme-color {
  display: flex;
  flex-direction: column;
  gap: 12px;
  width: 100%;
}

.custom-theme-color :deep(.n-color-picker) {
  width: 100%;
}

.custom-theme-hint {
  font-size: 12px;
  line-height: 1.55;
}

.custom-theme-preview {
  display: flex;
  align-items: center;
  gap: 10px;
  padding: 10px 12px;
  border: 1px solid var(--eb-border);
  border-radius: 12px;
  background: var(--eb-surface-soft);
}

.custom-theme-preview-swatch {
  display: grid;
  place-items: center;
  flex-shrink: 0;
  width: 44px;
  height: 44px;
  border-radius: 12px;
  box-shadow: inset 0 0 0 1px rgb(0 0 0 / 8%);
  color: #fff;
  font-size: 15px;
  font-weight: 700;
  text-shadow: 0 1px 2px rgb(0 0 0 / 25%);
}

.custom-theme-preview-meta {
  display: flex;
  flex-direction: column;
  gap: 2px;
  min-width: 0;
}

.custom-theme-preview-meta strong {
  color: var(--eb-text);
  font-size: 13px;
  font-variant-numeric: tabular-nums;
}

.custom-theme-preview-meta span {
  color: var(--eb-text-tertiary);
  font-size: 11px;
}
</style>

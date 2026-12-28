import type { GlobalThemeOverrides } from 'naive-ui'

/**
 * 主题系统（唯一来源）
 *
 * 颜色分两层：
 * - 品牌色：8 组主题色，每组按浅 / 深模式分别推导：
 *   - 浅色：primary 及 hover / pressed 均保证在白底与 soft 浅底上可读；
 *     softText 使用 deep（浅底上的文字用深色，不再直接用 primary）
 *   - 深色：primary / hover / pressed 向白色混合提亮，保证在深色表面上可读；
 *     主按钮文字使用深色（contrast），soft 使用「表面色 + 主色」混合的深底
 * - 中性色：背景 / 表面 / 浮层 / 边框 / 文字 / 禁用态等。
 *
 * 消费方式：
 * 1. Naive UI 组件：themeOverridesFor() 覆盖 common 与 Menu，注入 NConfigProvider，
 *    让 Naive 组件的背景、文字、边框、输入框、弹层与自写 CSS 使用同一套 token
 * 2. 自写 CSS：cssVarsFor() 写入 --eb-* 变量（浅 / 深各一套）
 * 3. style.css 的 :root / [data-theme='dark'] 保留默认值，供首屏 JS 执行前使用
 */

export interface ThemePalette {
  primary: string
  hover: string
  pressed: string
  deep: string
  soft: string
}

function hexToRgb(hex: string): [number, number, number] {
  const value = hex.slice(1)
  const full =
    value.length === 3
      ? value
          .split('')
          .map((c) => c + c)
          .join('')
      : value
  return [
    parseInt(full.slice(0, 2), 16),
    parseInt(full.slice(2, 4), 16),
    parseInt(full.slice(4, 6), 16),
  ]
}

function mixHex(from: string, to: string, ratio: number): string {
  const a = hexToRgb(from)
  const b = hexToRgb(to)
  const mixed = a.map((value, index) => Math.round(value * (1 - ratio) + b[index]! * ratio))
  return `#${mixed.map((v) => v.toString(16).padStart(2, '0')).join('')}`
}

function withAlpha(hex: string, alpha: number): string {
  const [r, g, b] = hexToRgb(hex)
  return `rgba(${r}, ${g}, ${b}, ${alpha})`
}

/** 规范化十六进制颜色：支持 #rgb / #rrggbb（可省略 #）；非法返回 null */
export function normalizeHexColor(value: string | null | undefined): string | null {
  if (!value) return null
  const match = /^#?([0-9a-f]{3}|[0-9a-f]{6})$/i.exec(value.trim())
  if (!match) return null
  let hex = match[1]!.toLowerCase()
  if (hex.length === 3) {
    hex = hex
      .split('')
      .map((c) => c + c)
      .join('')
  }
  return `#${hex}`
}

export function isThemeColorKey(value: string): value is ThemeColorKey {
  return Object.prototype.hasOwnProperty.call(THEME_COLORS, value)
}

function relativeLuminance(hex: string): number {
  const [r, g, b] = hexToRgb(hex).map((value) => {
    const channel = value / 255
    return channel <= 0.03928
      ? channel / 12.92
      : ((channel + 0.055) / 1.055) ** 2.4
  }) as [number, number, number]
  return 0.2126 * r + 0.7152 * g + 0.0722 * b
}

export function contrastTextFor(hex: string): string {
  return relativeLuminance(hex) > 0.45 ? '#111827' : '#ffffff'
}

/** 浅色模式下 hover / pressed 向黑色混合（比主色更深，同时文字对比度更高） */
function palette(primary: string, deep: string, soft: string): ThemePalette {
  return {
    primary,
    hover: mixHex(primary, '#000000', 0.08),
    pressed: mixHex(primary, '#000000', 0.18),
    deep,
    soft,
  }
}

export const THEME_COLORS = {
  blue: palette('#2563eb', '#1e3a8a', '#e8f0ff'),
  cyan: palette('#0e7490', '#164e63', '#e6fbff'),
  green: palette('#047857', '#064e3b', '#e6f8f1'),
  amber: palette('#b45309', '#78350f', '#fdf3e3'),
  red: palette('#b91c1c', '#7f1d1d', '#fdedec'),
  violet: palette('#7c3aed', '#4c1d95', '#f3ecfe'),
  pink: palette('#be185d', '#831843', '#fdedf5'),
  slate: palette('#475569', '#0f172a', '#eef2f7'),
} satisfies Record<string, ThemePalette>

export type ThemeColorKey = keyof typeof THEME_COLORS

export const DEFAULT_THEME_COLOR: ThemeColorKey = 'blue'

export interface NeutralTokens {
  bg: string
  surface: string
  surfaceSoft: string
  border: string
  borderSoft: string
  text: string
  textStrong: string
  textSecondary: string
  textTertiary: string
  textDisabled: string
  navText: string
  headerBg: string
  navHover: string
  hover: string
  pressed: string
  modal: string
  popover: string
  input: string
  inputDisabled: string
  tableHeader: string
  tag: string
  rail: string
  progressRail: string
  scrollbar: string
  scrollbarHover: string
  placeholder: string
  icon: string
  iconHover: string
  iconPressed: string
  iconDisabled: string
  error: string
  warning: string
  success: string
  shadow: string
  shelfTop: string
  shelfBody: string
  shelfEdge: string
  shelfShadow: string
}

export const NEUTRALS: { light: NeutralTokens; dark: NeutralTokens } = {
  light: {
    bg: '#f5f7fa',
    surface: '#ffffff',
    surfaceSoft: '#f8fafc',
    border: '#e2e8f0',
    borderSoft: '#f1f5f9',
    text: '#1f2937',
    textStrong: '#334155',
    textSecondary: '#64748b',
    textTertiary: '#7b8a9e',
    textDisabled: '#94a3b8',
    navText: '#475569',
    headerBg: 'rgb(255 255 255 / 88%)',
    navHover: 'rgb(15 23 42 / 5%)',
    hover: 'rgba(15, 23, 42, 0.05)',
    pressed: 'rgba(15, 23, 42, 0.09)',
    modal: '#ffffff',
    popover: '#ffffff',
    input: '#ffffff',
    inputDisabled: '#f1f5f9',
    tableHeader: '#f8fafc',
    tag: '#f1f5f9',
    rail: '#e2e8f0',
    progressRail: '#eef2f7',
    scrollbar: 'rgba(15, 23, 42, 0.25)',
    scrollbarHover: 'rgba(15, 23, 42, 0.4)',
    placeholder: '#94a3b8',
    icon: '#64748b',
    iconHover: '#475569',
    iconPressed: '#334155',
    iconDisabled: '#cbd5e1',
    error: '#dc2626',
    warning: '#f0a020',
    success: '#18a058',
    shadow: 'rgb(15 23 42 / 10%)',
    shelfTop: '#eee2d0',
    shelfBody: '#d8bd9a',
    shelfEdge: '#b8976f',
    shelfShadow: 'rgb(90 64 34 / 22%)',
  },
  dark: {
    bg: '#0f172a',
    surface: '#1e293b',
    surfaceSoft: '#27354a',
    border: '#334155',
    borderSoft: '#2b394e',
    text: '#e2e8f0',
    textStrong: '#f1f5f9',
    textSecondary: '#94a3b8',
    textTertiary: '#8ba0b8',
    textDisabled: '#64748b',
    navText: '#cbd5e1',
    headerBg: 'rgb(30 41 59 / 85%)',
    navHover: 'rgb(255 255 255 / 6%)',
    hover: 'rgba(255, 255, 255, 0.07)',
    pressed: 'rgba(255, 255, 255, 0.12)',
    modal: '#1e293b',
    popover: '#27354a',
    input: '#27354a',
    inputDisabled: '#1e293b',
    tableHeader: '#27354a',
    tag: '#334155',
    rail: '#334155',
    progressRail: '#27354a',
    scrollbar: 'rgba(255, 255, 255, 0.22)',
    scrollbarHover: 'rgba(255, 255, 255, 0.36)',
    placeholder: '#94a3b8',
    icon: '#94a3b8',
    iconHover: '#cbd5e1',
    iconPressed: '#e2e8f0',
    iconDisabled: '#64748b',
    error: '#f87171',
    warning: '#f2c97d',
    success: '#63e2b7',
    shadow: 'rgb(0 0 0 / 38%)',
    shelfTop: '#63513f',
    shelfBody: '#4d3d2f',
    shelfEdge: '#382c22',
    shelfShadow: 'rgb(0 0 0 / 42%)',
  },
}

interface ResolvedTheme {
  primary: string
  hover: string
  pressed: string
  deep: string
  soft: string
  softText: string
  contrast: string
  ring: string
  brandFrom: string
  brandTo: string
}

/** 颜色选择值：预设 key 或自定义十六进制颜色（#rrggbb） */
export type ThemeColor = ThemeColorKey | string

function paletteFor(color: ThemeColor): { palette: ThemePalette; custom: boolean } {
  if (isThemeColorKey(color)) {
    return { palette: THEME_COLORS[color], custom: false }
  }
  const primary = normalizeHexColor(color) ?? THEME_COLORS[DEFAULT_THEME_COLOR].primary
  return {
    custom: true,
    palette: {
      primary,
      hover: mixHex(primary, '#000000', 0.08),
      pressed: mixHex(primary, '#000000', 0.18),
      deep: mixHex(primary, '#000000', 0.42),
      soft: mixHex(primary, '#ffffff', 0.88),
    },
  }
}

/** 获取某个主题色选择值的主色（用于菜单色块 / 预览） */
export function themeColorSwatch(color: ThemeColor): string {
  return paletteFor(color).palette.primary
}

function resolveTheme(color: ThemeColor, isDark: boolean): ResolvedTheme {
  const { palette: c, custom } = paletteFor(color)
  if (!isDark) {
    return {
      primary: c.primary,
      hover: c.hover,
      pressed: c.pressed,
      deep: c.deep,
      soft: c.soft,
      softText: c.deep,
      contrast: custom ? contrastTextFor(c.primary) : '#ffffff',
      ring: withAlpha(c.primary, 0.2),
      brandFrom: c.deep,
      brandTo: c.primary,
    }
  }
  const lightBase = custom && relativeLuminance(c.primary) > 0.55
  const primary = mixHex(c.primary, '#ffffff', lightBase ? 0.12 : 0.46)
  const hover = mixHex(c.primary, '#ffffff', lightBase ? 0.26 : 0.58)
  const pressed = mixHex(c.primary, '#ffffff', lightBase ? 0.02 : 0.4)
  const soft = mixHex(NEUTRALS.dark.surface, primary, 0.18)
  return {
    primary,
    hover,
    pressed,
    deep: mixHex(c.primary, '#ffffff', 0.18),
    soft,
    softText: custom
      ? mixHex(primary, '#ffffff', 0.18)
      : mixHex(c.primary, '#ffffff', 0.66),
    contrast: '#0b1220',
    ring: withAlpha(primary, 0.3),
    brandFrom: c.deep,
    brandTo: c.primary,
  }
}

/**
 * 某个主题色 + 深浅模式对应的 Naive UI 全局覆盖：
 * common 对齐自写 CSS 的表面 / 文字 / 边框 / 输入框 / 浮层 token，
 * 避免 Naive 默认灰色与页面海军蓝表面混用产生割裂感。
 */
export function themeOverridesFor(
  key: ThemeColor,
  isDark = false,
): GlobalThemeOverrides {
  const p = resolveTheme(key, isDark)
  const n = NEUTRALS[isDark ? 'dark' : 'light']
  return {
    common: {
      primaryColor: p.primary,
      primaryColorHover: p.hover,
      primaryColorPressed: p.pressed,
      primaryColorSuppl: p.primary,
      // 主按钮文字：浅色白字，深色用深色字（深色主色已提亮）
      baseColor: p.contrast,
      fontFamily:
        "system-ui, -apple-system, 'Segoe UI', Roboto, 'Helvetica Neue', 'Noto Sans SC', 'PingFang SC', 'Microsoft YaHei', sans-serif",
      borderRadius: '8px',
      borderRadiusSmall: '6px',
      textColorBase: n.text,
      textColor1: isDark ? n.textStrong : n.text,
      textColor2: n.text,
      textColor3: n.textSecondary,
      textColorDisabled: n.textDisabled,
      placeholderColor: n.placeholder,
      placeholderColorDisabled: n.textDisabled,
      iconColor: n.icon,
      iconColorHover: n.iconHover,
      iconColorPressed: n.iconPressed,
      iconColorDisabled: n.iconDisabled,
      borderColor: n.border,
      dividerColor: n.borderSoft,
      cardColor: n.surface,
      modalColor: n.modal,
      popoverColor: n.popover,
      tableColor: n.surface,
      tableHeaderColor: n.tableHeader,
      bodyColor: n.bg,
      inputColor: n.input,
      inputColorDisabled: n.inputDisabled,
      hoverColor: n.hover,
      pressedColor: n.pressed,
      actionColor: n.hover,
      tagColor: n.tag,
      railColor: n.rail,
      progressRailColor: n.progressRail,
      scrollbarColor: n.scrollbar,
      scrollbarColorHover: n.scrollbarHover,
    },
    Menu: {
      colorItemActive: p.soft,
      textColorActive: p.softText,
    },
  }
}

/** 某个主题色 + 深浅模式对应的 CSS 变量（供手写 scoped CSS 消费） */
export function cssVarsFor(
  key: ThemeColor,
  isDark = false,
): Record<string, string> {
  const p = resolveTheme(key, isDark)
  const n = NEUTRALS[isDark ? 'dark' : 'light']
  return {
    '--eb-primary': p.primary,
    '--eb-primary-hover': p.hover,
    '--eb-primary-pressed': p.pressed,
    '--eb-primary-deep': p.deep,
    '--eb-primary-soft': p.soft,
    '--eb-primary-soft-text': p.softText,
    '--eb-primary-contrast': p.contrast,
    '--eb-primary-ring': p.ring,
    '--eb-brand-gradient': `linear-gradient(135deg, ${p.brandFrom}, ${p.brandTo})`,
    '--eb-hero-gradient': `linear-gradient(135deg, ${p.brandFrom}, ${p.primary} 55%, ${p.brandTo})`,
    '--eb-bg': n.bg,
    '--eb-surface': n.surface,
    '--eb-surface-soft': n.surfaceSoft,
    '--eb-border': n.border,
    '--eb-border-soft': n.borderSoft,
    '--eb-text': n.text,
    '--eb-text-secondary': n.textSecondary,
    '--eb-text-tertiary': n.textTertiary,
    '--eb-text-strong': n.textStrong,
    '--eb-nav-text': n.navText,
    '--eb-header-bg': n.headerBg,
    '--eb-nav-hover': n.navHover,
    '--eb-error': n.error,
    '--eb-warning': n.warning,
    '--eb-success': n.success,
    '--eb-shadow': n.shadow,
    '--eb-shelf-top': n.shelfTop,
    '--eb-shelf-body': n.shelfBody,
    '--eb-shelf-edge': n.shelfEdge,
    '--eb-shelf-shadow': n.shelfShadow,
  }
}

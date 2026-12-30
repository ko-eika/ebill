import { h } from 'vue'
import { NIcon } from 'naive-ui'

/**
 * 手绘线性图标（24 viewBox、描边 currentColor），
 * 统一用 Naive UI 的 NIcon 包装（尺寸 / 颜色 / 与 NButton、NMenu 图标位集成）。
 * 每个图标都是一个函数式组件：`<GridIcon :size="18" />` 或 `() => h(GridIcon)`。
 */
export interface IconProps {
  size?: number
}

function icon(paths: string[]) {
  return (props: IconProps = {}) =>
    h(
      NIcon,
      { size: props.size ?? 18 },
      {
        default: () =>
          h(
            'svg',
            {
              viewBox: '0 0 24 24',
              fill: 'none',
              'aria-hidden': 'true',
            },
            paths.map((d) =>
              h('path', {
                d,
                stroke: 'currentColor',
                'stroke-width': 2,
                'stroke-linecap': 'round',
                'stroke-linejoin': 'round',
              }),
            ),
          ),
      },
    )
}

/** 新增 */
export const PlusIcon = icon(['M12 5v14', 'M5 12h14'])

/** 移除 / 减少 */
export const MinusIcon = icon(['M5 12h14'])

/** 更多操作：三点 */
export const MoreIcon = icon(['M12 5.5h.01', 'M12 12h.01', 'M12 18.5h.01'])

/** 向右箭头（进入 / 展开） */
export const ChevronRightIcon = icon(['M9 18l6-6-6-6'])

/** 账本：笔记本 */
export const BookIcon = icon([
  'M4 19.5A2.5 2.5 0 0 1 6.5 17H20',
  'M6.5 2H20v20H6.5A2.5 2.5 0 0 1 4 19.5v-15A2.5 2.5 0 0 1 6.5 2z',
])

/** 总览：四宫格 */
export const GridIcon = icon([
  'M4 4h6.5v6.5H4z',
  'M13.5 4H20v6.5h-6.5z',
  'M4 13.5h6.5V20H4z',
  'M13.5 13.5H20V20h-6.5z',
])

/** 账单：单据 */
export const ReceiptIcon = icon([
  'M7 3h7l4 4v14H7z',
  'M14 3v4h4',
  'M10 12h6',
  'M10 16h6',
])

/** 分类：标签 */
export const TagIcon = icon([
  'M12.6 2.6 21 11l-8.4 8.4a2 2 0 0 1-2.8 0L2.6 11.8A2 2 0 0 1 2 10.4V4a2 2 0 0 1 2-2h6.4a2 2 0 0 1 1.4.6z',
  'M7.5 7.5h.01',
])

/** 统计：柱状图 */
export const ChartIcon = icon(['M3 3v18h18', 'M18 17V9', 'M13 17V5', 'M8 17v-3'])

/** 用户管理：双人 */
export const UsersIcon = icon([
  'M16 21v-2a4 4 0 0 0-4-4H6a4 4 0 0 0-4 4v2',
  'M9 11a4 4 0 1 0 0-8 4 4 0 0 0 0 8z',
  'M22 21v-2a4 4 0 0 0-3-3.87',
  'M16 3.13a4 4 0 0 1 0 7.75',
])

/** 外观：月亮 */
export const MoonIcon = icon(['M21 12.79A9 9 0 1 1 11.21 3 7 7 0 0 0 21 12.79Z'])

/** 移动端菜单 */
export const MenuIcon = icon(['M4 6h16', 'M4 12h16', 'M4 18h16'])

/** 语言：地球 */
export const GlobeIcon = icon([
  'M12 3a9 9 0 1 0 0 18 9 9 0 0 0 0-18z',
  'M3 12h18',
  'M12 3a14.5 14.5 0 0 1 0 18 14.5 14.5 0 0 1 0-18z',
])

/** 主题：调色板 */
export const PaletteIcon = icon([
  'M12 2C6.5 2 2 6.5 2 12s4.5 10 10 10c.93 0 1.65-.75 1.65-1.69 0-.44-.18-.83-.44-1.12-.29-.29-.44-.66-.44-1.13A1.64 1.64 0 0 1 14.44 16.4h2c3.05 0 5.55-2.5 5.55-5.56C21.97 6.01 17.46 2 12 2z',
  'M13.5 6.5h.01',
  'M17.5 10.5h.01',
  'M8.5 7.5h.01',
  'M6.5 12.5h.01',
])

/** 退出登录：开门 */
export const LogOutIcon = icon([
  'M9 21H5a2 2 0 0 1-2-2V5a2 2 0 0 1 2-2h4',
  'M16 17l5-5-5-5',
  'M21 12H9',
])

/** 收起/展开（收起态由 CSS 旋转 180°） */
export const ChevronLeftIcon = icon(['M15 18l-6-6 6-6'])

/** 下拉展开提示 */
export const CaretDownIcon = icon(['M6 9l6 6 6-6'])

/** 关闭：× */
export const CloseIcon = icon(['M18 6 6 18', 'M6 6l12 12'])

/** 下载 */
export const DownloadIcon = icon([
  'M21 15v4a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2v-4',
  'M7 10l5 5 5-5',
  'M12 15V3',
])

/** 在新窗口打开 */
export const OpenInNewIcon = icon([
  'M18 13v6a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2V8a2 2 0 0 1 2-2h6',
  'M15 3h6v6',
  'M10 14 21 3',
])

/** 文件夹 */
export const FolderIcon = icon([
  'M3 7a2 2 0 0 1 2-2h4l2 2h8a2 2 0 0 1 2 2v8a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2z',
])

/** 附件：回形针 */
export const AttachIcon = icon([
  'm21.44 11.05-9.19 9.19a6 6 0 0 1-8.49-8.49l8.57-8.57A4 4 0 1 1 18 8.84l-8.59 8.57a2 2 0 0 1-2.83-2.83l8.49-8.48',
])

/** 重命名 / 编辑用文本光标样式（简化：铅笔） */
export const EditIcon = icon([
  'M12 20h9',
  'M16.5 3.5a2.12 2.12 0 0 1 3 3L7 19l-4 1 1-4z',
])

/** 上传 */
export const UploadIcon = icon([
  'M12 19V5',
  'M5 12l7-7 7 7',
])

/** AI 助手：闪烁星芒 */
export const SparklesIcon = icon([
  'M12 3l1.9 4.6L18.5 9.5l-4.6 1.9L12 16l-1.9-4.6L5.5 9.5l4.6-1.9z',
  'M19 15l.9 2.1L22 18l-2.1.9L19 21l-.9-2.1L16 18l2.1-.9z',
  'M5 15l.7 1.6L7.3 17.3l-1.6.7L5 19.6l-.7-1.6L2.7 17.3l1.6-.7z',
])

/** 模型管理：芯片 */
export const CpuIcon = icon([
  'M6 6h12v12H6z',
  'M9 9h6v6H9z',
  'M9 2v3',
  'M15 2v3',
  'M9 19v3',
  'M15 19v3',
  'M2 9h3',
  'M2 15h3',
  'M19 9h3',
  'M19 15h3',
])

/** 发送：纸飞机 */
export const SendIcon = icon([
  'M22 2 11 13',
  'M22 2l-7 20-4-9-9-4z',
])

/** 图片 */
export const ImageIcon = icon([
  'M3 5a2 2 0 0 1 2-2h14a2 2 0 0 1 2 2v14a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2z',
  'M8.5 10a1.5 1.5 0 1 0 0-3 1.5 1.5 0 0 0 0 3z',
  'M21 15l-5-5L5 21',
])

/** 刷新 / 新对话 */
export const RefreshIcon = icon([
  'M21 12a9 9 0 1 1-2.64-6.36',
  'M21 3v6h-6',
])

/** 提示：信息 */
export const InfoIcon = icon([
  'M12 3a9 9 0 1 0 0 18 9 9 0 0 0 0-18z',
  'M12 11v5',
  'M12 8h.01',
])

/** 复制 */
export const CopyIcon = icon([
  'M9 9h11v11H9z',
  'M5 15V5a1 1 0 0 1 1-1h9',
])

/** 完成 / 复制成功 */
export const CheckIcon = icon(['M20 6 9 17l-5-5'])

/** 停止生成 */
export const StopIcon = icon(['M7 7h10v10H7z'])

/** 对话历史 */
export const HistoryIcon = icon([
  'M3 12a9 9 0 1 0 3-6.7L3 8',
  'M3 3v5h5',
  'M12 7v5l3 2',
])

/** 搜索 */
export const SearchIcon = icon([
  'M11 19a8 8 0 1 0 0-16 8 8 0 0 0 0 16z',
  'M21 21l-4.35-4.35',
])

/** 回到底部 */
export const ArrowDownIcon = icon(['M12 5v14', 'M19 12l-7 7-7-7'])

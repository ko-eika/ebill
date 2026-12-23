import { h, type Component, type VNode } from 'vue'
import { NIcon } from 'naive-ui'
import Apple from '@vicons/tabler/es/Apple'
import Barbell from '@vicons/tabler/es/Barbell'
import Bolt from '@vicons/tabler/es/Bolt'
import Book from '@vicons/tabler/es/Book'
import Briefcase from '@vicons/tabler/es/Briefcase'
import Brush from '@vicons/tabler/es/Brush'
import Building from '@vicons/tabler/es/Building'
import BuildingBank from '@vicons/tabler/es/BuildingBank'
import Bus from '@vicons/tabler/es/Bus'
import Camera from '@vicons/tabler/es/Camera'
import Car from '@vicons/tabler/es/Car'
import Clock from '@vicons/tabler/es/Clock'
import Coffee from '@vicons/tabler/es/Coffee'
import DeviceGamepad from '@vicons/tabler/es/DeviceGamepad'
import Droplet from '@vicons/tabler/es/Droplet'
import Flame from '@vicons/tabler/es/Flame'
import Gift from '@vicons/tabler/es/Gift'
import Heart from '@vicons/tabler/es/Heart'
import Home from '@vicons/tabler/es/Home'
import Movie from '@vicons/tabler/es/Movie'
import Music from '@vicons/tabler/es/Music'
import Phone from '@vicons/tabler/es/Phone'
import Plane from '@vicons/tabler/es/Plane'
import Plant from '@vicons/tabler/es/Plant'
import Plug from '@vicons/tabler/es/Plug'
import Receipt from '@vicons/tabler/es/Receipt'
import School from '@vicons/tabler/es/School'
import Shield from '@vicons/tabler/es/Shield'
import Shirt from '@vicons/tabler/es/Shirt'
import ShoppingCart from '@vicons/tabler/es/ShoppingCart'
import Sofa from '@vicons/tabler/es/Sofa'
import Star from '@vicons/tabler/es/Star'
import Tag from '@vicons/tabler/es/Tag'
import Tools from '@vicons/tabler/es/Tools'
import ToolsKitchen2 from '@vicons/tabler/es/ToolsKitchen2'
import Wallet from '@vicons/tabler/es/Wallet'
import Wand from '@vicons/tabler/es/Wand'
import Wifi from '@vicons/tabler/es/Wifi'
import type { IconProps } from './icons'
import { tablerIconMap } from './tablerCatalog'

/** 分类可选图标：基于 @vicons/tabler 图标库，统一用 NIcon 包装 */
function categoryIcon(icon: Component) {
  return (props: IconProps = {}): VNode =>
    h(NIcon, { size: props.size ?? 18 }, { default: () => h(icon) })
}

/** 原有分类图标语义 key 与 Tabler 图标组件名的映射（保留旧数据 key 不变） */
export const CATEGORY_ICON_TABLER_NAMES: Record<string, string> = {
  food: 'ToolsKitchen2',
  coffee: 'Coffee',
  apple: 'Apple',
  transport: 'Bus',
  car: 'Car',
  travel: 'Plane',
  shopping: 'ShoppingCart',
  shirt: 'Shirt',
  beauty: 'Wand',
  home: 'Home',
  sofa: 'Sofa',
  appliance: 'Plug',
  utilities: 'Droplet',
  electricity: 'Bolt',
  flame: 'Flame',
  building: 'Building',
  tools: 'Tools',
  brush: 'Brush',
  fun: 'DeviceGamepad',
  movie: 'Movie',
  music: 'Music',
  camera: 'Camera',
  sports: 'Barbell',
  health: 'Heart',
  study: 'School',
  book: 'Book',
  work: 'Briefcase',
  finance: 'Wallet',
  bank: 'BuildingBank',
  receipt: 'Receipt',
  shield: 'Shield',
  phone: 'Phone',
  wifi: 'Wifi',
  gift: 'Gift',
  star: 'Star',
  plant: 'Plant',
  clock: 'Clock',
  other: 'Tag',
}

/** Tabler 组件名 -> 语义 key 的反查（用于图标选择器显示中文标签） */
export const TABLER_TO_CATEGORY_KEY: Record<string, string> = Object.fromEntries(
  Object.entries(CATEGORY_ICON_TABLER_NAMES).map(([key, name]) => [name, key]),
)

export const CATEGORY_ICON_KEYS = [
  'food',
  'coffee',
  'apple',
  'transport',
  'car',
  'travel',
  'shopping',
  'shirt',
  'beauty',
  'home',
  'sofa',
  'appliance',
  'utilities',
  'electricity',
  'flame',
  'building',
  'tools',
  'brush',
  'fun',
  'movie',
  'music',
  'camera',
  'sports',
  'health',
  'study',
  'book',
  'work',
  'finance',
  'bank',
  'receipt',
  'shield',
  'phone',
  'wifi',
  'gift',
  'star',
  'plant',
  'clock',
  'other',
] as const

export type CategoryIconKey = (typeof CATEGORY_ICON_KEYS)[number]

export const CATEGORY_ICONS: Record<string, (props?: IconProps) => VNode> = {
  food: categoryIcon(ToolsKitchen2),
  coffee: categoryIcon(Coffee),
  apple: categoryIcon(Apple),
  transport: categoryIcon(Bus),
  car: categoryIcon(Car),
  travel: categoryIcon(Plane),
  shopping: categoryIcon(ShoppingCart),
  shirt: categoryIcon(Shirt),
  beauty: categoryIcon(Wand),
  home: categoryIcon(Home),
  sofa: categoryIcon(Sofa),
  appliance: categoryIcon(Plug),
  utilities: categoryIcon(Droplet),
  electricity: categoryIcon(Bolt),
  flame: categoryIcon(Flame),
  building: categoryIcon(Building),
  tools: categoryIcon(Tools),
  brush: categoryIcon(Brush),
  fun: categoryIcon(DeviceGamepad),
  movie: categoryIcon(Movie),
  music: categoryIcon(Music),
  camera: categoryIcon(Camera),
  sports: categoryIcon(Barbell),
  health: categoryIcon(Heart),
  study: categoryIcon(School),
  book: categoryIcon(Book),
  work: categoryIcon(Briefcase),
  finance: categoryIcon(Wallet),
  bank: categoryIcon(BuildingBank),
  receipt: categoryIcon(Receipt),
  shield: categoryIcon(Shield),
  phone: categoryIcon(Phone),
  wifi: categoryIcon(Wifi),
  gift: categoryIcon(Gift),
  star: categoryIcon(Star),
  plant: categoryIcon(Plant),
  clock: categoryIcon(Clock),
  other: categoryIcon(Tag),
}

export function getCategoryIcon(icon: string | undefined) {
  if (!icon) return undefined
  if (CATEGORY_ICONS[icon]) return CATEGORY_ICONS[icon]
  const dynamicIcon = tablerIconMap.value?.[icon]
  if (!dynamicIcon) return undefined
  return categoryIcon(dynamicIcon)
}

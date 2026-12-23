import type { AvatarGroupOption, DropdownOption } from 'naive-ui'

/** 成员头像组选项（无头像图片，用姓名首字显示） */
export type MemberAvatarOption = AvatarGroupOption & {
  id: string
  name: string
  letter: string
}

export function memberAvatarOption(id: string, name: string): MemberAvatarOption {
  const trimmed = name.trim() || '—'
  return {
    id,
    name: trimmed,
    letter: trimmed.slice(0, 1).toUpperCase(),
    src: '',
  }
}

export function memberAvatarOptions(
  members: Array<{ id: string; name: string }>,
): MemberAvatarOption[] {
  return members.map((member) => memberAvatarOption(member.id, member.name))
}

/** 头像组「+N」下拉菜单项：列出剩余成员姓名 */
export function memberAvatarDropdownOptions(
  options: MemberAvatarOption[],
): DropdownOption[] {
  return options.map((option) => ({
    key: option.id,
    label: option.name,
  }))
}

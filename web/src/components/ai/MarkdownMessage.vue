<script setup lang="ts">
import { computed, onBeforeUnmount, ref } from 'vue'
import { useI18n } from 'vue-i18n'
import { CheckIcon, CopyIcon } from '@/components/icons'

interface MdListBlock {
  type: 'list'
  ordered: boolean
  items: Array<{ text: string; checked?: boolean }>
}

interface MdTableBlock {
  type: 'table'
  header: string[]
  rows: string[][]
}

type MdBlock =
  | { type: 'code'; lang: string; code: string }
  | { type: 'heading'; level: number; text: string }
  | { type: 'blockquote'; lines: string[] }
  | { type: 'hr' }
  | { type: 'paragraph'; lines: string[] }
  | MdListBlock
  | MdTableBlock

const props = defineProps<{
  content: string
}>()

const { t } = useI18n()
const copiedIndex = ref(-1)
let copiedTimer: ReturnType<typeof setTimeout> | null = null

function escapeHtml(value: string): string {
  return value
    .replace(/&/g, '&amp;')
    .replace(/</g, '&lt;')
    .replace(/>/g, '&gt;')
    .replace(/"/g, '&quot;')
}

/** 安全的内联 Markdown 渲染：先转义全部 HTML，再恢复受控的行内标记 */
function renderInline(raw: string): string {
  let text = escapeHtml(raw)
  const tokens: string[] = []
  text = text.replace(/`([^`\n]+)`/g, (_m, code: string) => {
    tokens.push(`<code>${code}</code>`)
    return `\u0000${tokens.length - 1}\u0000`
  })
  text = text.replace(
    /\[([^\]]+)\]\((https?:\/\/[^\s)]+|mailto:[^\s)]+)\)/g,
    (_m, label: string, url: string) =>
      `<a href="${url}" target="_blank" rel="noopener noreferrer">${label}</a>`,
  )
  text = text
    .replace(/\*\*([^*\n]+)\*\*/g, '<strong>$1</strong>')
    .replace(/__([^_\n]+)__/g, '<strong>$1</strong>')
    .replace(/~~([^~\n]+)~~/g, '<del>$1</del>')
    .replace(/(^|[^*])\*([^*\n]+)\*(?!\*)/g, '$1<em>$2</em>')
  text = text.replace(/\u0000(\d+)\u0000/g, (_m, index: string) => tokens[Number(index)] ?? '')
  return text
}

function splitTableRow(line: string): string[] {
  let trimmed = line.trim()
  if (trimmed.startsWith('|')) trimmed = trimmed.slice(1)
  if (trimmed.endsWith('|')) trimmed = trimmed.slice(0, -1)
  return trimmed.split('|').map((cell) => cell.trim())
}

function isTableSeparator(line: string): boolean {
  const cells = splitTableRow(line)
  return cells.length > 0 && cells.every((cell) => /^:?-{3,}:?$/.test(cell))
}

function startsBlock(line: string): boolean {
  return (
    /^```|^~~~/.test(line) ||
    /^#{1,6}\s+/.test(line) ||
    /^>\s?/.test(line) ||
    /^\s*([-*_])(?:\s*\1){2,}\s*$/.test(line) ||
    /^\s*([-*+]|\d+[.)])\s+/.test(line)
  )
}

function parseBlocks(source: string): MdBlock[] {
  const lines = source.replace(/\r\n?/g, '\n').split('\n')
  const blocks: MdBlock[] = []
  let index = 0
  while (index < lines.length) {
    const line = lines[index] ?? ''
    if (!line.trim()) {
      index += 1
      continue
    }
    const fence = line.match(/^\s*(```+|~~~+)\s*([^\s`]*)\s*$/)
    if (fence) {
      const marker = fence[1]!
      const lang = fence[2] ?? ''
      const codeLines: string[] = []
      index += 1
      while (index < lines.length) {
        const current = lines[index] ?? ''
        if (current.trim().startsWith(marker.slice(0, 3))) {
          index += 1
          break
        }
        codeLines.push(current)
        index += 1
      }
      blocks.push({ type: 'code', lang, code: codeLines.join('\n') })
      continue
    }
    const heading = line.match(/^(#{1,6})\s+(.*)$/)
    if (heading) {
      blocks.push({ type: 'heading', level: heading[1]!.length, text: heading[2]!.trim() })
      index += 1
      continue
    }
    if (/^\s*([-*_])(?:\s*\1){2,}\s*$/.test(line)) {
      blocks.push({ type: 'hr' })
      index += 1
      continue
    }
    if (line.trim().startsWith('>')) {
      const quoteLines: string[] = []
      while (index < lines.length && (lines[index] ?? '').trim().startsWith('>')) {
        quoteLines.push((lines[index] ?? '').trim().replace(/^>\s?/, ''))
        index += 1
      }
      blocks.push({ type: 'blockquote', lines: quoteLines })
      continue
    }
    // 管道表格：表头 + 分隔行 + 数据行
    if (line.includes('|') && index + 1 < lines.length && isTableSeparator(lines[index + 1] ?? '')) {
      const header = splitTableRow(line)
      const rows: string[][] = []
      index += 2
      while (index < lines.length && (lines[index] ?? '').includes('|')) {
        const row = splitTableRow(lines[index] ?? '')
        if (!row.length) break
        rows.push(row)
        index += 1
      }
      blocks.push({ type: 'table', header, rows })
      continue
    }
    const listMatch = line.match(/^\s*([-*+]|\d+[.)])\s+(.*)$/)
    if (listMatch) {
      const ordered = /\d/.test(listMatch[1]!)
      const items: Array<{ text: string; checked?: boolean }> = []
      while (index < lines.length) {
        const current = lines[index] ?? ''
        const match = current.match(/^\s*([-*+]|\d+[.)])\s+(.*)$/)
        if (!match) break
        const currentOrdered = /\d/.test(match[1]!)
        if (currentOrdered !== ordered) break
        const raw = match[2]!.trim()
        const task = raw.match(/^\[([ xX])\]\s+(.*)$/)
        items.push(
          task
            ? { text: task[2]!, checked: task[1]!.toLowerCase() === 'x' }
            : { text: raw },
        )
        index += 1
      }
      blocks.push({ type: 'list', ordered, items })
      continue
    }
    const paragraphLines: string[] = []
    while (index < lines.length) {
      const current = lines[index] ?? ''
      if (!current.trim()) break
      if (paragraphLines.length > 0 && startsBlock(current)) break
      // 下一行开始表格
      if (
        index + 1 < lines.length &&
        current.includes('|') &&
        isTableSeparator(lines[index + 1] ?? '')
      ) {
        break
      }
      paragraphLines.push(current)
      index += 1
    }
    if (paragraphLines.length) {
      blocks.push({ type: 'paragraph', lines: paragraphLines })
    } else {
      index += 1
    }
  }
  return blocks
}

const blocks = computed(() => parseBlocks(props.content))

function inlineHtml(text: string): string {
  return renderInline(text)
}

function paragraphHtml(line: string): string {
  const safe = renderInline(line)
    .replace(/\*\*\*([^*\n]+)\*\*\*/g, '<strong><em>$1</em></strong>')
  return safe
}

async function copyCode(code: string, index: number): Promise<void> {
  try {
    await navigator.clipboard.writeText(code)
  } catch {
    const textarea = document.createElement('textarea')
    textarea.value = code
    textarea.style.position = 'fixed'
    textarea.style.opacity = '0'
    document.body.appendChild(textarea)
    textarea.select()
    document.execCommand('copy')
    textarea.remove()
  }
  copiedIndex.value = index
  if (copiedTimer) clearTimeout(copiedTimer)
  copiedTimer = setTimeout(() => {
    copiedIndex.value = -1
  }, 1600)
}

onBeforeUnmount(() => {
  if (copiedTimer) clearTimeout(copiedTimer)
})
</script>

<template>
  <n-el class="md-content">
    <template v-for="(block, index) in blocks" :key="index">
      <n-el v-if="block.type === 'code'" class="md-code">
        <n-el class="md-code-head">
          <n-el tag="span" class="md-code-lang">{{ block.lang || 'code' }}</n-el>
          <n-button text size="tiny" class="md-code-copy" @click="copyCode(block.code, index)">
            <template #icon>
              <CheckIcon v-if="copiedIndex === index" :size="14" />
              <CopyIcon v-else :size="14" />
            </template>
            {{ copiedIndex === index ? t('aiAssistant.copied') : t('aiAssistant.copyCode') }}
          </n-button>
        </n-el>
        <n-el tag="pre" class="md-code-pre"><n-el tag="code">{{ block.code }}</n-el></n-el>
      </n-el>

      <n-el
        v-else-if="block.type === 'heading'"
        tag="h4"
        class="md-heading"
        :class="`md-h${Math.min(block.level, 4)}`"
        v-html="inlineHtml(block.text)"
      />

      <n-el v-else-if="block.type === 'hr'" tag="hr" class="md-hr" />

      <n-el v-else-if="block.type === 'blockquote'" tag="blockquote" class="md-quote">
        <n-el v-for="(line, i) in block.lines" :key="i" tag="p" v-html="inlineHtml(line)" />
      </n-el>

      <n-el v-else-if="block.type === 'list'" class="md-list-wrap">
        <n-el
          :tag="block.ordered ? 'ol' : 'ul'"
          class="md-list"
          :class="{ 'is-ordered': block.ordered }"
        >
          <li v-for="(item, i) in block.items" :key="i" class="md-list-item">
            <n-el v-if="item.checked !== undefined" class="md-task-box">
              <n-checkbox :checked="item.checked" disabled size="small" />
            </n-el>
            <n-el tag="span" class="md-list-text" v-html="inlineHtml(item.text)" />
          </li>
        </n-el>
      </n-el>

      <n-el v-else-if="block.type === 'table'" class="md-table-wrap">
        <table class="md-table">
          <thead>
            <tr>
              <th v-for="(cell, i) in block.header" :key="i" v-html="inlineHtml(cell)" />
            </tr>
          </thead>
          <tbody>
            <tr v-for="(row, ri) in block.rows" :key="ri">
              <td v-for="(cell, ci) in row" :key="ci" v-html="inlineHtml(cell)" />
            </tr>
          </tbody>
        </table>
      </n-el>

      <n-el v-else tag="p" class="md-para">
        <template v-for="(line, i) in block.lines" :key="i">
          <br v-if="i > 0" />
          <n-el tag="span" v-html="paragraphHtml(line)" />
        </template>
      </n-el>
    </template>
  </n-el>
</template>

<style scoped>
.md-content {
  display: flex;
  flex-direction: column;
  gap: 8px;
  min-width: 0;
  color: inherit;
  font-size: 13.5px;
  line-height: 1.7;
  overflow-wrap: anywhere;
}

.md-para,
.md-quote p {
  margin: 0;
}

.md-heading {
  margin: 4px 0 0;
  line-height: 1.45;
}

.md-h1 {
  font-size: 17px;
}

.md-h2 {
  font-size: 15.5px;
}

.md-h3,
.md-h4 {
  font-size: 14px;
}

.md-hr {
  width: 100%;
  margin: 4px 0;
  border: none;
  border-top: 1px solid var(--eb-border);
}

.md-quote {
  margin: 0;
  padding: 4px 10px;
  border-left: 3px solid var(--eb-primary);
  color: var(--eb-text-secondary);
  background: var(--eb-surface-soft);
  border-radius: 0 8px 8px 0;
}

.md-list-wrap {
  min-width: 0;
}

.md-list {
  margin: 0;
  padding-left: 20px;
}

.md-list-item {
  margin: 2px 0;
}

.md-task-box {
  display: inline-flex;
  margin: 0 4px 0 -18px;
  vertical-align: middle;
}

.md-list-text {
  display: inline;
}

.md-content :deep(code) {
  padding: 1px 5px;
  border-radius: 5px;
  background: var(--eb-surface-soft);
  color: var(--eb-primary-soft-text);
  font-family: ui-monospace, SFMono-Regular, Menlo, Consolas, monospace;
  font-size: 0.92em;
}

.md-content :deep(a) {
  color: var(--eb-primary-soft-text);
  text-decoration: underline;
  text-underline-offset: 2px;
}

.md-code {
  overflow: hidden;
  border: 1px solid var(--eb-border);
  border-radius: 10px;
  background: var(--eb-surface-soft);
}

.md-code-head {
  display: flex;
  align-items: center;
  justify-content: space-between;
  padding: 5px 8px 5px 12px;
  border-bottom: 1px solid var(--eb-border);
  color: var(--eb-text-tertiary);
  font-size: 11px;
}

.md-code-lang {
  font-family: ui-monospace, SFMono-Regular, Menlo, Consolas, monospace;
}

.md-code-pre {
  margin: 0;
  padding: 10px 12px;
  overflow: auto;
  max-height: 360px;
  color: var(--eb-text);
  font-family: ui-monospace, SFMono-Regular, Menlo, Consolas, monospace;
  font-size: 12.5px;
  line-height: 1.6;
}

.md-code-pre code {
  padding: 0;
  background: transparent;
  color: inherit;
}

.md-table-wrap {
  overflow-x: auto;
  max-width: 100%;
}

.md-table {
  width: 100%;
  border-collapse: collapse;
  font-size: 12.5px;
}

.md-table th,
.md-table td {
  padding: 6px 10px;
  border: 1px solid var(--eb-border);
  text-align: left;
  vertical-align: top;
}

.md-table th {
  background: var(--eb-surface-soft);
  font-weight: 600;
}
</style>

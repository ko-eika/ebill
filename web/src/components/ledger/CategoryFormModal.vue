<script setup lang="ts">
import { computed, h, reactive, ref, watch } from 'vue'
import { useI18n } from 'vue-i18n'
// 组件由 NaiveUiResolver 按需自动引入，这里只导入 hooks 与类型
import {
  useMessage,
  type FormInst,
  type FormRules,
  type TreeSelectOption,
  type TreeSelectRenderLabel,
  type TreeSelectRenderTag,
} from 'naive-ui'
import {
  PALETTE_COLORS,
  categorySubtreeIds,
  type Ledger,
  type LedgerCategory,
} from '@/mock/ledgers'
import { getApiErrorMessage } from '@/api/http'
import {
  CATEGORY_ICON_KEYS,
  CATEGORY_ICON_TABLER_NAMES,
  TABLER_TO_CATEGORY_KEY,
  getCategoryIcon,
  type CategoryIconKey,
} from '@/components/categoryIcons'
import { loadTablerIcons, tablerIconMap } from '@/components/tablerCatalog'
import CategoryMark from './CategoryMark.vue'
import { useLedgerStore } from '@/stores/ledgers'

const props = defineProps<{
  show: boolean
  ledger: Ledger
  category: LedgerCategory | null
  /** 新建子分类时预选的父级 */
  defaultParentId?: string | null
}>()

const emit = defineEmits<{
  'update:show': [value: boolean]
  saved: []
}>()

const { t } = useI18n()
const message = useMessage()
const store = useLedgerStore()
const formRef = ref<FormInst | null>(null)
const submitting = ref(false)

const form = reactive({
  name: '',
  color: PALETTE_COLORS[0]!,
  icon: '',
  parentId: null as string | null,
})

// ---- 全量 Tabler 图标选择器 ----

const NONE_ICON = '__none__'
const ICON_COLUMNS = 8
const ICON_PANEL_HEIGHT = 220

type IconTab = 'common' | 'all'

const iconTab = ref<IconTab>('common')
const iconKeyword = ref('')
const iconLoading = ref(false)
const iconLoadError = ref(false)

const commonIconChoices = computed<string[]>(() => [
  NONE_ICON,
  ...CATEGORY_ICON_KEYS,
])

const filteredCommonChoices = computed(() => {
  const kw = iconKeyword.value.trim().toLowerCase()
  if (!kw) return commonIconChoices.value
  return commonIconChoices.value.filter((name) => {
    if (name === NONE_ICON) {
      return t('categories.iconNone').toLowerCase().includes(kw)
    }
    return (
      name.toLowerCase().includes(kw) ||
      t(`categories.icons.${name}`).toLowerCase().includes(kw)
    )
  })
})

const allIconNames = computed(() =>
  Object.keys(tablerIconMap.value ?? {}).sort((a, b) => a.localeCompare(b)),
)

const filteredIconNames = computed(() => {
  const kw = iconKeyword.value.trim().toLowerCase()
  if (!kw) return allIconNames.value
  return allIconNames.value.filter((name) => {
    if (name.toLowerCase().includes(kw)) return true
    const semantic = TABLER_TO_CATEGORY_KEY[name]
    return semantic
      ? t(`categories.icons.${semantic}`).toLowerCase().includes(kw)
      : false
  })
})

const iconChoices = computed(() => {
  const kw = iconKeyword.value.trim().toLowerCase()
  const includeNone =
    !kw || t('categories.iconNone').toLowerCase().includes(kw)
  return [
    ...(includeNone ? [NONE_ICON] : []),
    ...filteredIconNames.value,
  ]
})

const iconRows = computed(() => {
  const rows: Array<{ key: number; names: string[] }> = []
  for (let i = 0; i < iconChoices.value.length; i += ICON_COLUMNS) {
    rows.push({ key: i, names: iconChoices.value.slice(i, i + ICON_COLUMNS) })
  }
  return rows
})

const selectedTablerName = computed(() =>
  form.icon ? (CATEGORY_ICON_TABLER_NAMES[form.icon] ?? form.icon) : null,
)

const selectedCommonKey = computed(() => {
  if (!form.icon) return null
  if (CATEGORY_ICON_KEYS.includes(form.icon as CategoryIconKey)) {
    return form.icon
  }
  return TABLER_TO_CATEGORY_KEY[form.icon] ?? null
})

const currentIconCount = computed(() =>
  iconTab.value === 'common'
    ? filteredCommonChoices.value.length
    : iconChoices.value.length,
)

function iconLabel(name: string): string {
  if (name === NONE_ICON) return t('categories.iconNone')
  if (CATEGORY_ICON_KEYS.includes(name as CategoryIconKey)) {
    return t(`categories.icons.${name}`)
  }
  const semantic = TABLER_TO_CATEGORY_KEY[name]
  if (semantic) return t(`categories.icons.${semantic}`)
  return name
}

function previewIconLabel(): string {
  if (!form.icon) return t('categories.iconNone')
  if (CATEGORY_ICON_TABLER_NAMES[form.icon]) {
    return t(`categories.icons.${form.icon}`)
  }
  const semantic = TABLER_TO_CATEGORY_KEY[form.icon]
  if (semantic) return t(`categories.icons.${semantic}`)
  return form.icon
}

function pickIcon(name: string) {
  form.icon = name === NONE_ICON ? '' : name
}

async function ensureIconsLoaded() {
  if (tablerIconMap.value) {
    iconLoading.value = false
    iconLoadError.value = false
    return
  }
  iconLoading.value = true
  iconLoadError.value = false
  try {
    await loadTablerIcons()
  } catch {
    iconLoadError.value = true
  } finally {
    iconLoading.value = false
  }
}

const isEdit = computed(() => props.category !== null)
const title = computed(() =>
  isEdit.value ? t('categories.edit') : t('categories.add'),
)

/** 父级分类选项树：编辑时排除自身及其全部后代，避免成环 */
const parentTree = computed<TreeSelectOption[]>(() => {
  const excluded = new Set<string>()
  if (props.category) {
    for (const id of categorySubtreeIds(props.ledger, props.category.id)) {
      excluded.add(id)
    }
  }
  const build = (parentId: string | null): TreeSelectOption[] =>
    props.ledger.categories
      .filter((c) => c.parentId === parentId && !excluded.has(c.id))
      .map((c) => {
        const children = build(c.id)
        return {
          key: c.id,
          label: c.name,
          icon: c.icon,
          color: c.color,
          children: children.length > 0 ? children : undefined,
        }
      })
  return build(null)
})

function renderParentOption(option: TreeSelectOption, size: number) {
  const icon = typeof option.icon === 'string' ? option.icon : ''
  const color =
    typeof option.color === 'string' ? option.color : 'var(--eb-text-tertiary)'
  return h(
    'span',
    {
      style: {
        display: 'inline-flex',
        alignItems: 'center',
        gap: '6px',
        minWidth: 0,
      },
    },
    [
      h(CategoryMark, { icon, color, size }),
      h(
        'span',
        {
          style: {
            overflow: 'hidden',
            textOverflow: 'ellipsis',
            whiteSpace: 'nowrap',
          },
        },
        String(option.label ?? ''),
      ),
    ],
  )
}

const renderParentTreeLabel: TreeSelectRenderLabel = ({ option }) =>
  renderParentOption(option, 18)

const renderParentTag: TreeSelectRenderTag = ({ option }) =>
  renderParentOption(option, 16)

const rules = computed<FormRules>(() => ({
  name: [
    {
      validator: () => {
        const name = form.name.trim()
        if (!name) return new Error(t('categories.reqName'))
        const duplicate = props.ledger.categories.some(
          (c) =>
            c.id !== props.category?.id &&
            c.parentId === form.parentId &&
            c.name.trim() === name,
        )
        return duplicate ? new Error(t('categories.dupName')) : true
      },
      trigger: ['input', 'blur'],
    },
  ],
}))

watch(
  () => props.show,
  (show) => {
    if (!show) return
    iconKeyword.value = ''
    const currentIcon = props.category?.icon ?? ''
    const isCommonIcon =
      !currentIcon ||
      CATEGORY_ICON_KEYS.includes(currentIcon as CategoryIconKey) ||
      Boolean(TABLER_TO_CATEGORY_KEY[currentIcon]) ||
      Boolean(CATEGORY_ICON_TABLER_NAMES[currentIcon])
    iconTab.value = isCommonIcon ? 'common' : 'all'
    if (iconTab.value === 'all') void ensureIconsLoaded()
    if (props.category) {
      form.name = props.category.name
      form.color = props.category.color
      form.icon = props.category.icon ?? ''
      form.parentId = props.category.parentId
    } else {
      form.name = ''
      form.color =
        PALETTE_COLORS[props.ledger.categories.length % PALETTE_COLORS.length]!
      form.icon = ''
      form.parentId = props.defaultParentId ?? null
    }
  },
)

watch(iconTab, (tab) => {
  if (tab === 'all') void ensureIconsLoaded()
})

function close() {
  if (!submitting.value) {
    emit('update:show', false)
  }
}

function handleEnter(event: KeyboardEvent) {
  if (event.isComposing || event.keyCode === 229) return
  event.preventDefault()
  void handleSubmit()
}

async function handleSubmit() {
  try {
    await formRef.value?.validate()
  } catch {
    return
  }

  submitting.value = true
  try {
    const input = {
      name: form.name.trim(),
      color: form.color,
      icon: form.icon,
      parentId: form.parentId ?? null,
    }
    try {
      if (props.category) {
        await store.updateCategory(props.ledger.id, props.category.id, input)
        message.success(t('categories.msgUpdated'))
      } else {
        await store.addCategory(props.ledger.id, input)
        message.success(t('categories.msgCreated'))
      }
      emit('saved')
      emit('update:show', false)
    } catch (error) {
      message.error(getApiErrorMessage(error, t('categories.errSave')))
    }
  } finally {
    submitting.value = false
  }
}
</script>

<template>
  <n-modal
    :show="show"
    preset="card"
    :title="title"
    :style="{ width: 'min(560px, calc(100vw - 32px))' }"
    :content-style="{ maxHeight: 'calc(100vh - 160px)', overflowY: 'auto' }"
    :mask-closable="!submitting"
    :closable="!submitting"
    @update:show="emit('update:show', $event)"
  >
    <n-form
      ref="formRef"
      class="category-form"
      :model="form"
      :rules="rules"
      label-placement="top"
      @keydown.enter="handleEnter"
    >
      <n-el class="category-identity">
        <n-el class="category-mark-col">
          <n-color-picker
            :value="form.color"
            :show-alpha="false"
            :swatches="PALETTE_COLORS"
            @update:value="(value: string | null) => { if (value) form.color = value }"
          >
            <template #trigger="{ value, onClick, ref: triggerRef }">
              <n-el
                :ref="triggerRef"
                class="category-head-mark"
                role="button"
                tabindex="0"
                :aria-label="t('categories.color')"
                :title="t('categories.color')"
                @click="onClick?.()"
              >
                <CategoryMark
                  :icon="form.icon"
                  :color="value || form.color"
                  :size="64"
                />
              </n-el>
            </template>
          </n-color-picker>
        </n-el>

        <n-el class="category-identity-fields">
          <n-el tag="span" class="category-icon-name" :title="previewIconLabel()">
            {{ previewIconLabel() }}
          </n-el>
          <n-form-item path="parentId" :show-label="false" class="category-parent-item">
            <n-tree-select
              v-model:value="form.parentId"
              class="full-width"
              size="small"
              :bordered="true"
              clearable
              default-expand-all
              :show-path="false"
              :options="parentTree"
              :render-label="renderParentTreeLabel"
              :render-tag="renderParentTag"
              :placeholder="t('categories.parentPh')"
            />
          </n-form-item>
          <n-form-item path="name" :show-label="false" class="category-name-item">
            <n-input
              v-model:value="form.name"
              size="small"
              :bordered="true"
              :placeholder="t('categories.namePh')"
              :maxlength="20"
            />
          </n-form-item>
        </n-el>
      </n-el>

      <n-el class="category-icon-panel">
        <n-el class="icon-section-head">
          <n-el tag="span" class="section-label">{{ t('categories.icon') }}</n-el>
          <n-radio-group v-model:value="iconTab" size="small">
            <n-radio-button value="common">
              {{ t('categories.iconTabCommon') }}
            </n-radio-button>
            <n-radio-button value="all">
              {{ t('categories.iconTabAll') }}
            </n-radio-button>
          </n-radio-group>
        </n-el>

        <n-input
          v-model:value="iconKeyword"
          size="small"
          clearable
          :placeholder="t('categories.iconSearchPh')"
        />

        <n-el class="icon-panel-body">
          <n-el v-if="iconTab === 'common'" class="icon-grid-wrap">
            <n-el
              v-if="filteredCommonChoices.length === 0"
              class="icon-status"
            >
              {{ t('categories.iconSearchEmpty') }}
            </n-el>
            <n-el v-else class="icon-grid">
              <n-tooltip v-for="name in filteredCommonChoices" :key="name">
                <template #trigger>
                  <n-button
                    quaternary
                    circle
                    class="icon-swatch"
                    :class="{
                      'is-active':
                        name === NONE_ICON
                          ? !form.icon
                          : selectedCommonKey === name,
                    }"
                    :aria-label="iconLabel(name)"
                    :aria-pressed="
                      name === NONE_ICON
                        ? !form.icon
                        : selectedCommonKey === name
                    "
                    @click="pickIcon(name)"
                  >
                    <template #icon>
                      <CategoryMark
                        v-if="name === NONE_ICON"
                        :icon="''"
                        :color="form.color"
                        :size="18"
                      />
                      <component
                        v-else
                        :is="getCategoryIcon(name)"
                        :size="18"
                      />
                    </template>
                  </n-button>
                </template>
                {{ iconLabel(name) }}
              </n-tooltip>
            </n-el>
          </n-el>

          <n-spin v-else :show="iconLoading" size="small">
            <n-el v-if="iconLoadError" class="icon-status">
              {{ t('categories.iconLoadFailed') }}
            </n-el>
            <n-virtual-list
              v-else-if="iconRows.length > 0"
              :items="iconRows"
              :item-size="40"
              :style="{ height: `${ICON_PANEL_HEIGHT}px` }"
            >
              <template #default="{ item }">
                <n-el class="icon-row">
                  <n-tooltip v-for="name in item.names" :key="name">
                    <template #trigger>
                      <n-button
                        quaternary
                        circle
                        class="icon-swatch"
                        :class="{
                          'is-active':
                            name === NONE_ICON
                              ? !form.icon
                              : selectedTablerName === name,
                        }"
                        :aria-label="iconLabel(name)"
                        :aria-pressed="
                          name === NONE_ICON
                            ? !form.icon
                            : selectedTablerName === name
                        "
                        @click="pickIcon(name)"
                      >
                        <template #icon>
                          <CategoryMark
                            v-if="name === NONE_ICON"
                            :icon="''"
                            :color="form.color"
                            :size="18"
                          />
                          <component
                            v-else
                            :is="getCategoryIcon(name)"
                            :size="18"
                          />
                        </template>
                      </n-button>
                    </template>
                    {{ iconLabel(name) }}
                  </n-tooltip>
                </n-el>
              </template>
            </n-virtual-list>
            <n-el v-else class="icon-status">
              {{ t('categories.iconSearchEmpty') }}
            </n-el>
          </n-spin>
        </n-el>

        <n-el class="icon-panel-foot">
          <n-el tag="span" class="icon-count">
            {{ t('categories.iconCount', { n: currentIconCount }) }}
          </n-el>
        </n-el>
      </n-el>
    </n-form>

    <template #footer>
      <n-space justify="end" :size="12">
        <n-button :disabled="submitting" @click="close">{{
          t('common.cancel')
        }}</n-button>
        <n-button type="primary" :loading="submitting" @click="handleSubmit">
          {{ isEdit ? t('common.save') : t('common.create') }}
        </n-button>
      </n-space>
    </template>
  </n-modal>
</template>

<style scoped>
.full-width {
  width: 100%;
}

.category-form :deep(.n-form-item) {
  margin-bottom: 10px;
}

.category-identity {
  display: flex;
  align-items: center;
  gap: 14px;
  min-width: 0;
  padding: 14px 12px;
  margin-bottom: 12px;
  border: 1px solid var(--eb-border);
  border-radius: 14px;
  background: var(--eb-surface-soft);
}

.category-mark-col {
  display: flex;
  flex-shrink: 0;
  align-items: center;
  justify-content: center;
}

.category-head-mark {
  display: flex;
  align-items: center;
  justify-content: center;
  flex-shrink: 0;
  width: 64px;
  height: 64px;
  padding: 0;
  border-radius: 18px;
  cursor: pointer;
  transition: box-shadow 0.15s ease;
}

.category-head-mark:hover,
.category-head-mark:focus-visible {
  box-shadow:
    0 0 0 2px var(--eb-surface),
    0 0 0 4px color-mix(in srgb, var(--eb-primary) 32%, transparent);
  outline: none;
}

.category-identity-fields {
  display: flex;
  flex: 1;
  flex-direction: column;
  gap: 4px;
  min-width: 0;
}

.category-icon-name {
  overflow: hidden;
  height: 16px;
  color: var(--eb-text-tertiary);
  font-size: 12px;
  line-height: 16px;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.category-identity-fields :deep(.n-form-item) {
  --n-blank-height: 28px !important;
  margin-bottom: 0;
}

.category-identity-fields :deep(.n-input__border),
.category-identity-fields :deep(.n-base-selection__border) {
  border: 1px solid
    color-mix(in srgb, var(--eb-text-tertiary) 38%, var(--eb-border)) !important;
}

.category-identity-fields :deep(.n-input--focus .n-input__border),
.category-identity-fields :deep(.n-base-selection--focus .n-base-selection__border),
.category-identity-fields :deep(.n-base-selection--active .n-base-selection__border) {
  border-color: var(--eb-primary) !important;
}

.category-identity-fields :deep(.category-parent-item .n-form-item-feedback-wrapper) {
  display: none;
}

/* 预先为名称校验提示保留固定一行空间，出现错误时不改变卡片/弹窗高度 */
.category-identity-fields :deep(.category-name-item .n-form-item-feedback-wrapper) {
  display: block;
  height: 16px;
  min-height: 16px;
  padding-top: 2px;
  overflow: hidden;
}

.category-identity-fields :deep(.category-name-item .n-form-item-feedback) {
  overflow: hidden;
  font-size: 11px;
  line-height: 14px;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.category-icon-panel {
  display: flex;
  flex-direction: column;
  gap: 8px;
  min-width: 0;
}

.icon-section-head {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 10px;
  min-height: 28px;
}

.section-label {
  color: var(--eb-text);
  font-size: 14px;
  font-weight: 500;
}

.icon-panel-body {
  height: 220px;
  min-height: 220px;
  overflow: hidden;
}

.icon-panel-body :deep(.n-spin-container),
.icon-panel-body :deep(.n-spin-content) {
  height: 100%;
}

.icon-grid-wrap {
  height: 100%;
  overflow-y: auto;
  padding: 2px;
  scrollbar-width: thin;
  scrollbar-color: var(--eb-border) transparent;
}

.icon-grid {
  display: grid;
  grid-template-columns: repeat(8, minmax(0, 1fr));
  align-content: start;
  gap: 6px 4px;
}

.icon-grid .icon-swatch,
.icon-row .icon-swatch {
  justify-self: center;
}

.icon-row {
  display: grid;
  grid-template-columns: repeat(8, minmax(0, 1fr));
  align-items: center;
  height: 40px;
  gap: 4px;
}

.icon-swatch {
  width: 34px;
  height: 34px;
  color: var(--eb-text-secondary);
  background: var(--eb-surface-soft);
}

.icon-swatch:hover {
  color: var(--eb-text);
}

.icon-swatch.is-active {
  color: var(--eb-primary-soft-text);
  background: var(--eb-primary-soft);
  box-shadow:
    0 0 0 1px var(--eb-primary),
    0 0 0 3px color-mix(in srgb, var(--eb-primary) 22%, transparent);
}

.icon-status {
  display: grid;
  place-items: center;
  height: 100%;
  min-height: 120px;
  color: var(--eb-text-tertiary);
  font-size: 12px;
}

.icon-panel-foot {
  display: flex;
  align-items: center;
  min-height: 16px;
}

.icon-count {
  color: var(--eb-text-tertiary);
  font-size: 11px;
  line-height: 1.3;
}
</style>

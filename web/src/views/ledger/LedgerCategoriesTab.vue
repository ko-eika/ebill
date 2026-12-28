<script setup lang="ts">
import { computed, ref } from 'vue'
import { useI18n } from 'vue-i18n'
import { useRoute } from 'vue-router'
import { useDialog, useMessage } from 'naive-ui'
import CategoryFormModal from '@/components/ledger/CategoryFormModal.vue'
import CategoryMark from '@/components/ledger/CategoryMark.vue'
import { PlusIcon } from '@/components/icons'
import { getApiErrorMessage } from '@/api/http'
import {
  categoryHasChildren,
  permissionsFor,
  type LedgerCategory,
} from '@/mock/ledgers'
import { useAuthStore } from '@/stores/auth'
import { useLedgerStore } from '@/stores/ledgers'
import { formatMoney } from '@/utils/format'

const { t } = useI18n()
const route = useRoute()
const auth = useAuthStore()
const store = useLedgerStore()
const dialog = useDialog()
const message = useMessage()

const ledger = computed(() => store.getLedger(String(route.params.id ?? '')))
const permissions = computed(() =>
  permissionsFor(ledger.value, auth.user?.id, auth.isAdmin),
)

const showForm = ref(false)
const editing = ref<LedgerCategory | null>(null)
const defaultParentId = ref<string | null>(null)

const rootCategories = computed<LedgerCategory[]>(() =>
  (ledger.value?.categories ?? []).filter((category) => category.parentId === null),
)

interface DescendantNode {
  category: LedgerCategory
  depth: number
}

/** 任意父分类下的全部后代（扁平化，按树形缩进展示；depth 从 1 开始） */
const descendantMap = computed(() => {
  const data = ledger.value
  const map = new Map<string, DescendantNode[]>()
  if (!data) return map
  const walk = (parentId: string, depth: number, out: DescendantNode[]) => {
    for (const child of data.categories.filter((c) => c.parentId === parentId)) {
      out.push({ category: child, depth })
      walk(child.id, depth + 1, out)
    }
  }
  for (const category of data.categories) {
    const out: DescendantNode[] = []
    walk(category.id, 1, out)
    map.set(category.id, out)
  }
  return map
})

function descendantsOf(parentId: string): DescendantNode[] {
  return descendantMap.value.get(parentId) ?? []
}

function secondLevelOf(rootId: string): LedgerCategory[] {
  return (ledger.value?.categories ?? []).filter((c) => c.parentId === rootId)
}

interface CategoryStats {
  count: number
  total: number
}

const categoryStats = computed(() => {
  const data = ledger.value
  const map = new Map<string, CategoryStats>()
  if (!data) return map
  const direct = new Map<string, { bills: Set<string>; total: number }>()
  for (const category of data.categories) {
    direct.set(category.id, { bills: new Set(), total: 0 })
  }
  for (const bill of data.bills) {
    for (const detail of bill.paymentDetails) {
      const entry = direct.get(detail.categoryId)
      if (!entry) continue
      entry.bills.add(bill.id)
      entry.total += detail.amount
    }
  }
  // 分类统计包含自身及所有子分类的付款明细，顶级分类卡片展示汇总
  for (const category of data.categories) {
    const self = direct.get(category.id)!
    const bills = new Set(self.bills)
    let total = self.total
    for (const { category: child } of descendantsOf(category.id)) {
      const childStats = direct.get(child.id)
      if (!childStats) continue
      for (const billId of childStats.bills) bills.add(billId)
      total += childStats.total
    }
    map.set(category.id, { count: bills.size, total })
  }
  return map
})

function statsOf(categoryId: string): CategoryStats {
  return categoryStats.value.get(categoryId) ?? { count: 0, total: 0 }
}

function openCreateRoot() {
  editing.value = null
  defaultParentId.value = null
  showForm.value = true
}

function openCreateChild(category: LedgerCategory) {
  editing.value = null
  defaultParentId.value = category.id
  showForm.value = true
}

function openEdit(category: LedgerCategory) {
  editing.value = category
  defaultParentId.value = null
  showForm.value = true
}

function confirmDelete(category: LedgerCategory) {
  const data = ledger.value
  if (!data) return
  const inUse =
    data.bills.some((bill) =>
      bill.paymentDetails.some((detail) => detail.categoryId === category.id),
    ) || categoryHasChildren(data, category.id)
  if (inUse) {
    message.warning(t('categories.inUse'))
    return
  }
  dialog.warning({
    title: t('categories.delete'),
    content: t('categories.confirmDelete', { name: category.name }),
    positiveText: t('categories.delete'),
    negativeText: t('common.cancel'),
    onPositiveClick: async () => {
      try {
        await store.deleteCategory(data.id, category.id)
        message.success(t('categories.msgDeleted'))
      } catch (error) {
        message.error(getApiErrorMessage(error, t('categories.errSave')))
      }
    },
  })
}
</script>

<template>
  <n-el v-if="ledger" class="categories-tab">
    <n-text depth="3" class="hint">
      {{
        permissions.canManageCategories
          ? t('categories.emptyHint')
          : t('categories.noPermission')
      }}
    </n-text>

    <n-card
      v-if="rootCategories.length === 0 && !permissions.canManageCategories"
      :bordered="true"
      class="empty-card"
    >
      <n-empty :description="t('categories.empty')" />
    </n-card>

    <n-el v-else class="category-grid">
      <n-card
        v-for="root in rootCategories"
        :key="root.id"
        :bordered="true"
        class="category-card"
      >
        <template #header>
          <n-el class="cat-head">
            <CategoryMark :icon="root.icon" :color="root.color" :size="28" />
            <n-el class="cat-head-text">
              <n-el tag="span" class="cat-name">{{ root.name }}</n-el>
              <n-el tag="span" class="cat-meta">
                {{ t('categories.billCount', { n: statsOf(root.id).count }) }}
                · {{ formatMoney(statsOf(root.id).total) }}
              </n-el>
            </n-el>
          </n-el>
        </template>
        <template #header-extra>
          <n-el
            v-if="permissions.canManageCategories"
            class="row-actions"
          >
            <n-button quaternary size="tiny" @click="openEdit(root)">
              {{ t('common.edit') }}
            </n-button>
            <n-button
              quaternary
              size="tiny"
              type="error"
              @click="confirmDelete(root)"
            >
              {{ t('common.delete') }}
            </n-button>
          </n-el>
        </template>

        <n-el class="cat-card-body">
          <n-scrollbar class="cat-card-scroll" style="height: 100%">
            <n-collapse class="cat-sub-collapse">
              <n-collapse-item
                v-for="child in secondLevelOf(root.id)"
                :key="child.id"
                :name="child.id"
              >
                <template #header>
                  <n-el class="cat-head cat-sub-head">
                    <CategoryMark
                      :icon="child.icon"
                      :color="child.color"
                      :size="22"
                    />
                    <n-el tag="span" class="cat-child-name">
                      {{ child.name }}
                    </n-el>
                    <n-el tag="span" class="cat-child-meta">
                      {{
                        t('categories.billCount', {
                          n: statsOf(child.id).count,
                        })
                      }}
                      · {{ formatMoney(statsOf(child.id).total) }}
                    </n-el>
                  </n-el>
                </template>
                <template #header-extra>
                  <n-el
                    v-if="permissions.canManageCategories"
                    class="row-actions"
                    @click.stop
                  >
                    <n-button
                      quaternary
                      size="tiny"
                      @click="openCreateChild(child)"
                    >
                      {{ t('categories.addChild') }}
                    </n-button>
                    <n-button quaternary size="tiny" @click="openEdit(child)">
                      {{ t('common.edit') }}
                    </n-button>
                    <n-button
                      quaternary
                      size="tiny"
                      type="error"
                      @click="confirmDelete(child)"
                    >
                      {{ t('common.delete') }}
                    </n-button>
                  </n-el>
                </template>

                <n-el class="cat-children">
                  <n-el
                    v-for="node in descendantsOf(child.id)"
                    :key="node.category.id"
                    class="cat-child"
                    :style="{ marginLeft: `${(node.depth - 1) * 18}px` }"
                  >
                    <n-el class="cat-child-main">
                      <CategoryMark
                        :icon="node.category.icon"
                        :color="node.category.color"
                        :size="20"
                      />
                      <n-el tag="span" class="cat-child-name">
                        {{ node.category.name }}
                      </n-el>
                      <n-el tag="span" class="cat-child-meta">
                        {{
                          t('categories.billCount', {
                            n: statsOf(node.category.id).count,
                          })
                        }}
                        · {{ formatMoney(statsOf(node.category.id).total) }}
                      </n-el>
                    </n-el>
                    <n-el
                      v-if="permissions.canManageCategories"
                      class="row-actions"
                    >
                      <n-button
                        quaternary
                        size="tiny"
                        @click="openCreateChild(node.category)"
                      >
                        {{ t('categories.addChild') }}
                      </n-button>
                      <n-button
                        quaternary
                        size="tiny"
                        @click="openEdit(node.category)"
                      >
                        {{ t('common.edit') }}
                      </n-button>
                      <n-button
                        quaternary
                        size="tiny"
                        type="error"
                        @click="confirmDelete(node.category)"
                      >
                        {{ t('common.delete') }}
                      </n-button>
                    </n-el>
                  </n-el>
                  <n-el
                    v-if="descendantsOf(child.id).length === 0"
                    tag="span"
                    class="cat-empty"
                  >
                    {{ t('categories.noChildren') }}
                  </n-el>
                </n-el>
              </n-collapse-item>
            </n-collapse>
            <n-el
              v-if="
                !permissions.canManageCategories &&
                secondLevelOf(root.id).length === 0
              "
              tag="span"
              class="cat-empty"
            >
              {{ t('categories.noChildren') }}
            </n-el>
          </n-scrollbar>
        </n-el>

        <template v-if="permissions.canManageCategories" #footer>
          <n-el
            class="cat-add-child"
            role="button"
            tabindex="0"
            @click="openCreateChild(root)"
            @keydown.enter="openCreateChild(root)"
          >
            <PlusIcon :size="14" />
            <n-el tag="span">{{ t('categories.addChild') }}</n-el>
          </n-el>
        </template>
      </n-card>

      <!-- 占位卡片：新建顶级分类 -->
      <n-card
        v-if="permissions.canManageCategories"
        class="category-card category-add-card"
        :bordered="true"
        content-style="display: flex; flex-direction: column; align-items: center; justify-content: center; gap: 10px; padding: 16px;"
        role="button"
        tabindex="0"
        :aria-label="t('categories.add')"
        @click="openCreateRoot"
        @keydown.enter="openCreateRoot"
      >
        <n-el class="cat-add-icon"><PlusIcon :size="22" /></n-el>
        <n-el tag="strong" class="cat-add-title">
          {{ t('categories.add') }}
        </n-el>
        <n-el tag="span" class="cat-add-hint">
          {{ t('categories.addHint') }}
        </n-el>
      </n-card>
    </n-el>

    <CategoryFormModal
      v-model:show="showForm"
      :ledger="ledger"
      :category="editing"
      :default-parent-id="defaultParentId"
    />
  </n-el>
</template>

<style scoped>
.categories-tab {
  display: grid;
  gap: 14px;
}

.hint {
  font-size: 12px;
}

.empty-card {
  border-radius: 14px;
}

.category-grid {
  display: grid;
  grid-template-columns: repeat(auto-fill, minmax(340px, 1fr));
  gap: 14px;
  align-items: start;
}

.category-card {
  height: 300px;
  border-radius: 14px;
  display: flex;
  flex-direction: column;
  overflow: hidden;
}

.category-add-card {
  border-style: dashed;
  border-color: var(--eb-border);
  background: color-mix(in srgb, var(--eb-surface) 72%, transparent);
  cursor: pointer;
  transition:
    border-color 0.15s ease,
    background 0.15s ease;
}

.category-add-card:hover,
.category-add-card:focus-visible {
  border-color: color-mix(in srgb, var(--eb-primary) 45%, var(--eb-border));
  background: color-mix(in srgb, var(--eb-primary) 5%, var(--eb-surface));
  outline: none;
}

.cat-add-icon {
  display: grid;
  place-items: center;
  width: 44px;
  height: 44px;
  border: 1px dashed color-mix(in srgb, var(--eb-primary) 40%, var(--eb-border));
  border-radius: 14px;
  background: var(--eb-primary-soft);
  color: var(--eb-primary-soft-text);
}

.cat-add-title {
  color: var(--eb-text);
  font-size: 14px;
  font-weight: 600;
}

.cat-add-hint {
  color: var(--eb-text-tertiary);
  font-size: 12px;
}

.category-card :deep(.n-card-header) {
  padding: 12px 14px;
}

.category-card :deep(.n-card-header__main) {
  min-width: 0;
  flex: 1;
}

.category-card :deep(.n-card-content) {
  flex: 1;
  min-height: 0;
  padding: 0 14px;
  display: flex;
  flex-direction: column;
  overflow: hidden;
}

.category-card :deep(.n-card__footer) {
  padding: 8px 12px 10px;
  border-top: 1px solid var(--eb-border-soft);
}

.cat-head {
  display: flex;
  align-items: center;
  gap: 10px;
  min-width: 0;
  width: 100%;
}

.cat-head-text {
  display: flex;
  flex-direction: column;
  gap: 2px;
  min-width: 0;
}

.cat-name {
  overflow: hidden;
  color: var(--eb-text);
  font-size: 14px;
  font-weight: 600;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.cat-meta,
.cat-child-meta {
  color: var(--eb-text-secondary);
  font-size: 11.5px;
  font-variant-numeric: tabular-nums;
  white-space: nowrap;
}

.cat-card-body {
  flex: 1;
  min-height: 0;
  overflow: hidden;
  padding: 2px 0 8px;
}

.cat-card-scroll {
  height: 100%;
}

.cat-card-scroll :deep(.n-scrollbar-content) {
  padding-right: 4px;
}

.cat-sub-collapse :deep(.n-collapse-item) {
  border-bottom: 1px solid var(--eb-border-soft);
}

.cat-sub-collapse :deep(.n-collapse-item:last-child) {
  border-bottom: none;
}

.cat-sub-collapse :deep(.n-collapse-item__header) {
  align-items: center;
  min-height: 38px;
  padding: 6px 2px;
}

.cat-sub-collapse :deep(.n-collapse-item__header-main) {
  min-width: 0;
  flex: 1;
}

.cat-sub-collapse :deep(.n-collapse-item__header-extra) {
  flex-shrink: 0;
}

.cat-sub-collapse :deep(.n-collapse-item__content-inner) {
  padding: 0 0 8px 4px;
}

.cat-sub-head {
  flex-wrap: wrap;
  gap: 4px 6px;
  width: 100%;
}

.cat-children {
  display: grid;
  gap: 6px;
}

.cat-child {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 4px 8px;
  padding: 6px 8px;
  border: 1px solid var(--eb-border-soft);
  border-radius: 10px;
  background: var(--eb-surface-soft);
  flex-wrap: wrap;
  min-width: 0;
}

.cat-child-main {
  display: inline-flex;
  align-items: center;
  gap: 6px;
  min-width: 0;
  flex: 1 1 140px;
}

.cat-child-name {
  overflow: hidden;
  color: var(--eb-text);
  font-size: 13px;
  font-weight: 500;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.cat-child .row-actions {
  margin-left: auto;
}

.cat-add-child {
  display: flex;
  align-items: center;
  justify-content: center;
  gap: 6px;
  padding: 7px 10px;
  border: 1px dashed var(--eb-border);
  border-radius: 10px;
  color: var(--eb-text-secondary);
  font-size: 12px;
  cursor: pointer;
  transition:
    border-color 0.15s ease,
    background 0.15s ease,
    color 0.15s ease;
}

.cat-add-child:hover,
.cat-add-child:focus-visible {
  border-color: color-mix(in srgb, var(--eb-primary) 45%, var(--eb-border));
  background: color-mix(in srgb, var(--eb-primary) 5%, var(--eb-surface));
  color: var(--eb-primary-soft-text);
  outline: none;
}

.cat-empty {
  padding: 6px 4px;
  color: var(--eb-text-tertiary);
  font-size: 12px;
}

@media (max-width: 640px) {
  .category-grid {
    grid-template-columns: 1fr;
  }

  .category-card:not(.category-add-card) {
    height: auto;
    min-height: 0;
  }

  .category-card:not(.category-add-card) .cat-card-body {
    flex: none;
  }

  .category-card:not(.category-add-card) .cat-card-scroll {
    height: auto !important;
  }

  .category-add-card {
    height: 168px;
  }
}
</style>

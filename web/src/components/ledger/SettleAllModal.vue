<script setup lang="ts">
import { computed, ref, watch } from 'vue'
import { useI18n } from 'vue-i18n'
// 组件由 NaiveUiResolver 按需自动引入，这里只导入 hooks
import { useMessage } from 'naive-ui'
import { memberOf, type Ledger } from '@/mock/ledgers'
import { getApiErrorMessage } from '@/api/http'
import { useLedgerStore } from '@/stores/ledgers'
import { formatMoney, todayISO } from '@/utils/format'

const props = defineProps<{
  show: boolean
  ledger: Ledger
  plan: Array<{ fromMemberId: string; toMemberId: string; amount: number }>
}>()

const emit = defineEmits<{
  'update:show': [value: boolean]
  saved: []
}>()

const { t } = useI18n()
const message = useMessage()
const store = useLedgerStore()
const submitting = ref(false)

interface SettleRow {
  fromMemberId: string
  toMemberId: string
  suggested: number
  amount: number | null
}

const rows = ref<SettleRow[]>([])
/** 本次一键结算的备注（默认「一键结算」，可修改 / 清空，支持多行） */
const note = ref('')

// 每次打开按当前结算方案重置，金额默认取建议值，可逐笔调整（如先结算部分）
watch(
  () => props.show,
  (show) => {
    if (!show) return
    rows.value = props.plan.map((item) => ({
      fromMemberId: item.fromMemberId,
      toMemberId: item.toMemberId,
      suggested: item.amount,
      amount: item.amount,
    }))
    note.value = t('settlements.settleAllNote')
  },
)

const totalCents = computed(() =>
  rows.value.reduce((sum, row) => sum + Math.round((row.amount ?? 0) * 100), 0),
)

function memberName(memberId: string): string {
  return memberOf(props.ledger, memberId)?.name ?? '—'
}

function close() {
  if (!submitting.value) {
    emit('update:show', false)
  }
}

async function handleSubmit() {
  if (submitting.value || totalCents.value <= 0) return
  submitting.value = true
  let count = 0
  try {
    const today = todayISO()
    const noteText = note.value.trim()
    for (const row of rows.value) {
      const amount = Math.round((row.amount ?? 0) * 100) / 100
      if (amount <= 0) continue
      await store.addSettlement(props.ledger.id, {
        fromMemberId: row.fromMemberId,
        toMemberId: row.toMemberId,
        amount,
        date: today,
        note: noteText,
        attachments: [],
      })
      count += 1
    }
    message.success(t('settlements.msgSettledAll', { n: count }))
    emit('saved')
    emit('update:show', false)
  } catch (error) {
    message.error(getApiErrorMessage(error, t('settlements.errSave')))
    if (count > 0) emit('saved')
  } finally {
    submitting.value = false
  }
}
</script>

<template>
  <n-modal
    :show="show"
    preset="card"
    :title="t('settlements.settleAll')"
    :style="{ width: 'min(520px, calc(100vw - 32px))' }"
    :mask-closable="!submitting"
    :closable="!submitting"
    @update:show="emit('update:show', $event)"
  >
    <n-text depth="3" class="hint">{{ t('settlements.settleAllHint') }}</n-text>

    <n-list :show-divider="false" class="settle-list">
      <n-list-item
        v-for="(row, index) in rows"
        :key="index"
        class="settle-row"
      >
        <n-flex justify="space-between" align="center" :size="12">
          <n-flex class="flow" align="center" :size="8" wrap>
            <n-text strong>{{ memberName(row.fromMemberId) }}</n-text>
            <n-text depth="3">→</n-text>
            <n-text strong>{{ memberName(row.toMemberId) }}</n-text>
          </n-flex>
          <n-el class="amount-cell">
            <n-input-number
              v-model:value="row.amount"
              class="amount-input"
              size="small"
              :min="0"
              :max="row.suggested"
              :precision="2"
              :show-button="false"
            >
              <template #prefix>¥</template>
            </n-input-number>
            <n-text depth="3" class="suggested">
              {{ t('settlements.suggestedAmount', { amount: formatMoney(row.suggested) }) }}
            </n-text>
          </n-el>
        </n-flex>
      </n-list-item>
    </n-list>

    <n-el class="note-field">
      <n-el tag="span" class="note-label">{{ t('settlements.note') }}</n-el>
      <n-input
        v-model:value="note"
        type="textarea"
        :autosize="{ minRows: 2, maxRows: 5 }"
        :placeholder="t('settlements.notePh')"
        :maxlength="500"
      />
    </n-el>

    <template #footer>
      <n-space justify="end" :size="12">
        <n-button :disabled="submitting" @click="close">{{
          t('common.cancel')
        }}</n-button>
        <n-button
          type="primary"
          :loading="submitting"
          :disabled="totalCents <= 0"
          @click="handleSubmit"
        >
          {{ t('settlements.settleConfirm') }}
        </n-button>
      </n-space>
    </template>
  </n-modal>
</template>

<style scoped>
.hint {
  display: block;
  margin: 0 0 14px;
  font-size: 12px;
  line-height: 1.6;
}

.settle-list {
  display: grid;
  gap: 8px;
  background: transparent;
}

.settle-list :deep(.n-list-item) {
  padding: 10px 12px;
  border: 1px solid var(--eb-border);
  border-radius: 10px;
  background: var(--eb-surface-soft);
}

.flow {
  font-size: 14px;
}

.amount-cell {
  display: flex;
  flex-direction: column;
  align-items: flex-end;
  gap: 2px;
  flex-shrink: 0;
}

.amount-input {
  width: 136px;
}

.suggested {
  font-size: 11px;
  font-variant-numeric: tabular-nums;
}

.note-field {
  display: grid;
  gap: 6px;
  margin-top: 14px;
}

.note-label {
  color: var(--eb-text-secondary);
  font-size: 12px;
}
</style>

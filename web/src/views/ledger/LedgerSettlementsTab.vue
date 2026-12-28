<script setup lang="ts">
import { computed, ref } from 'vue'
import { useI18n } from 'vue-i18n'
import { useRoute } from 'vue-router'
import { useDialog, useMessage } from 'naive-ui'
import SettlementFormModal from '@/components/ledger/SettlementFormModal.vue'
import AttachmentPreviewModal from '@/components/ledger/AttachmentPreviewModal.vue'
import TimelineAttachments from '@/components/ledger/TimelineAttachments.vue'
import SettleAllModal from '@/components/ledger/SettleAllModal.vue'
import { PlusIcon } from '@/components/icons'
import { getApiErrorMessage } from '@/api/http'
import {
  allocateCents,
  billPaidCents,
  billUnpaidCents,
  memberOf,
  permissionsFor,
  type BillAttachment,
  type Ledger,
  type Settlement,
} from '@/mock/ledgers'
import { useAuthStore } from '@/stores/auth'
import { useLedgerStore } from '@/stores/ledgers'
import { formatDateWithWeekday, formatMoney, todayISO } from '@/utils/format'

const { t, locale } = useI18n()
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
const editing = ref<Settlement | null>(null)
const showSettleAll = ref(false)
const previewVisible = ref(false)
const previewAttachment = ref<BillAttachment | null>(null)

function openAttachmentPreview(attachment: BillAttachment) {
  if (attachment.type.startsWith('image/')) return
  previewAttachment.value = attachment
  previewVisible.value = true
}

interface MemberSettleRow {
  memberId: string
  name: string
  /** 含未付款账目在内的总应承担 */
  totalShare: number
  totalShareCents: number
  /** 已付款账目的应承担 */
  paidShare: number
  /** 未付款账目的应承担 */
  unpaidShare: number
  unpaidShareCents: number
  /** 未付款账目中该成员涉及的笔数 */
  unpaidCount: number
  paid: number
  netTransfers: number
  balance: number
  /** 差额（单位：分），用于精确的清账计算 */
  balanceCents: number
}

/**
 * 成员结算：全部以「分」为单位整数运算，避免浮点误差。
 * 结算差额只按已付款账目计算（未付款尚未产生实际支付），
 * 同时单独统计含未付款的总应承担与未付款分摊，便于看清全貌。
 */
const memberRows = computed<MemberSettleRow[]>(() => {
  const data = ledger.value as Ledger | undefined
  if (!data) return []
  interface Entry {
    paid: number
    paidShare: number
    unpaidShare: number
    unpaidBillIds: Set<string>
    out: number
    incoming: number
  }
  const cents = new Map<string, Entry>()
  for (const member of data.members) {
    cents.set(member.id, {
      paid: 0,
      paidShare: 0,
      unpaidShare: 0,
      unpaidBillIds: new Set(),
      out: 0,
      incoming: 0,
    })
  }

  for (const bill of data.bills) {
    // 承担比例按承担明细金额权重计算；每条付款明细按付款人是否为空区分已付/未付
    const bearerWeights = bill.bearerDetails
      .filter((detail) => cents.has(detail.memberId) && detail.amount > 0)
      .map((detail) => ({
        memberId: detail.memberId,
        weight: Math.max(0, Math.round(detail.amount * 100)),
      }))
    for (const detail of bill.paymentDetails) {
      const amount = Math.round(detail.amount * 100)
      const isPaid = detail.memberId !== null
      if (isPaid && detail.memberId) {
        const payer = cents.get(detail.memberId)
        if (payer) payer.paid += amount
      }
      if (bearerWeights.length === 0) continue
      const shares = allocateCents(amount, bearerWeights)
      for (const [memberId, share] of shares) {
        const entry = cents.get(memberId)
        if (!entry) continue
        if (isPaid) {
          entry.paidShare += share
        } else {
          entry.unpaidShare += share
          entry.unpaidBillIds.add(bill.id)
        }
      }
    }
  }

  for (const settlement of data.settlements) {
    const amount = Math.round(settlement.amount * 100)
    const from = cents.get(settlement.fromMemberId)
    const to = cents.get(settlement.toMemberId)
    if (from) from.out += amount
    if (to) to.incoming += amount
  }

  return data.members.map((member) => {
    const c = cents.get(member.id)!
    const net = c.out - c.incoming
    const balance = c.paid - c.paidShare + net
    const totalShare = c.paidShare + c.unpaidShare
    return {
      memberId: member.id,
      name: member.name,
      totalShare: totalShare / 100,
      totalShareCents: totalShare,
      paidShare: c.paidShare / 100,
      unpaidShare: c.unpaidShare / 100,
      unpaidShareCents: c.unpaidShare,
      unpaidCount: c.unpaidBillIds.size,
      paid: c.paid / 100,
      netTransfers: net / 100,
      balance: balance / 100,
      balanceCents: balance,
    }
  })
})

/** 账本层面的总支出 / 已付款 / 未付款汇总 */
const settlementTotals = computed(() => {
  const data = ledger.value as Ledger | undefined
  if (!data) {
    return {
      total: 0,
      paidTotal: 0,
      unpaidTotal: 0,
      paidCount: 0,
      unpaidCount: 0,
      billCount: 0,
      paidPercent: 0,
    }
  }
  let totalCents = 0
  let paidCents = 0
  let unpaidCents = 0
  let paidCount = 0
  let unpaidCount = 0
  for (const bill of data.bills) {
    totalCents += Math.round(bill.amount * 100)
    const paid = billPaidCents(bill)
    const unpaid = billUnpaidCents(bill)
    paidCents += paid
    unpaidCents += unpaid
    if (paid > 0) paidCount += 1
    if (unpaid > 0) unpaidCount += 1
  }
  return {
    total: totalCents / 100,
    paidTotal: paidCents / 100,
    unpaidTotal: unpaidCents / 100,
    paidCount,
    unpaidCount,
    billCount: data.bills.length,
    paidPercent: totalCents > 0 ? Math.round((paidCents / totalCents) * 100) : 0,
  }
})

interface PlanRow {
  fromMemberId: string
  toMemberId: string
  amount: number
}

/** 清账方案：按当前差额计算成员之间还需转账的金额（多付者收、少付者付） */
const settlePlan = computed<PlanRow[]>(() => {
  const creditors = memberRows.value
    .filter((row) => row.balanceCents > 0)
    .map((row) => ({ id: row.memberId, cents: row.balanceCents }))
    .sort((a, b) => b.cents - a.cents)
  const debtors = memberRows.value
    .filter((row) => row.balanceCents < 0)
    .map((row) => ({ id: row.memberId, cents: -row.balanceCents }))
    .sort((a, b) => b.cents - a.cents)

  const plan: PlanRow[] = []
  let i = 0
  let j = 0
  while (i < creditors.length && j < debtors.length) {
    const amount = Math.min(creditors[i]!.cents, debtors[j]!.cents)
    if (amount > 0) {
      plan.push({
        fromMemberId: debtors[j]!.id,
        toMemberId: creditors[i]!.id,
        amount: amount / 100,
      })
    }
    creditors[i]!.cents -= amount
    debtors[j]!.cents -= amount
    if (creditors[i]!.cents <= 0) i += 1
    if (debtors[j]!.cents <= 0) j += 1
  }
  return plan
})

const todayDate = computed(() => todayISO())

interface TransferDayGroup {
  date: string
  items: Settlement[]
  total: number
}

/** 按日期分组（日期倒序，同一天转账卡片并排）；始终保留今天节点 */
const groupedTransfers = computed<TransferDayGroup[]>(() => {
  const data = ledger.value
  if (!data) return []
  const sorted = [...data.settlements].sort((a, b) => {
    if (a.date !== b.date) return a.date < b.date ? 1 : -1
    return b.createdAt - a.createdAt
  })
  const groups: TransferDayGroup[] = []
  for (const item of sorted) {
    const last = groups[groups.length - 1]
    if (last && last.date === item.date) {
      last.items.push(item)
      last.total = Math.round((last.total + item.amount) * 100) / 100
    } else {
      groups.push({ date: item.date, items: [item], total: item.amount })
    }
  }
  const today = todayDate.value
  if (!groups.some((group) => group.date === today)) {
    groups.push({ date: today, items: [], total: 0 })
  }
  return groups.sort((a, b) => (a.date === b.date ? 0 : a.date < b.date ? 1 : -1))
})

function groupStatus(group: TransferDayGroup): 'default' | 'success' {
  return group.items.length > 0 ? 'success' : 'default'
}

function letter(name: string): string {
  return name.trim().slice(0, 1).toUpperCase()
}

function memberName(memberId: string): string {
  if (!ledger.value) return '—'
  return memberOf(ledger.value, memberId)?.name ?? '—'
}

function signedMoney(value: number): string {
  if (Math.abs(value) < 0.005) return '—'
  return value > 0 ? `+${formatMoney(value)}` : formatMoney(value)
}

function balanceClass(balance: number): string {
  if (balance > 0.004) return 'is-over'
  if (balance < -0.004) return 'is-under'
  return 'is-settled'
}

function balanceText(balance: number): string {
  if (balance > 0.004) {
    return t('settlements.overpaid', { amount: formatMoney(balance) })
  }
  if (balance < -0.004) {
    return t('settlements.underpaid', { amount: formatMoney(-balance) })
  }
  return t('settlements.settled')
}

function openCreate() {
  if (!permissions.value.canWrite) return
  editing.value = null
  showForm.value = true
}

function openEdit(settlement: Settlement) {
  if (!permissions.value.canWrite) return
  editing.value = settlement
  showForm.value = true
}

function confirmDelete(settlement: Settlement) {
  const data = ledger.value
  if (!data || !permissions.value.canWrite) return
  dialog.warning({
    title: t('settlements.delete'),
    content: t('settlements.confirmDelete'),
    positiveText: t('settlements.delete'),
    negativeText: t('common.cancel'),
    onPositiveClick: async () => {
      try {
        await store.deleteSettlement(data.id, settlement.id)
        message.success(t('settlements.msgDeleted'))
      } catch (error) {
        message.error(getApiErrorMessage(error, t('common.errRequest')))
      }
    },
  })
}
</script>

<template>
  <n-el v-if="ledger" class="settlements-tab">
    <!-- 总览：总支出 / 已付款 / 未付款 -->
    <n-el class="settlement-summary">
      <n-el class="summary-item">
        <n-el tag="span" class="summary-label">{{ t('settlements.totalSpend') }}</n-el>
        <n-el tag="strong" class="summary-value">
          {{ formatMoney(settlementTotals.total) }}
        </n-el>
        <n-el tag="span" class="summary-sub">
          {{ t('settlements.billSummary', { n: settlementTotals.billCount }) }}
        </n-el>
      </n-el>
      <n-el class="summary-item is-paid">
        <n-el tag="span" class="summary-label">{{ t('settlements.paid') }}</n-el>
        <n-el tag="strong" class="summary-value">
          {{ formatMoney(settlementTotals.paidTotal) }}
        </n-el>
        <n-el tag="span" class="summary-sub">
          {{
            t('settlements.paidBillSummary', {
              n: settlementTotals.paidCount,
              pct: settlementTotals.paidPercent,
            })
          }}
        </n-el>
      </n-el>
      <n-el class="summary-item" :class="{ 'is-unpaid': settlementTotals.unpaidCount > 0 }">
        <n-el tag="span" class="summary-label">{{ t('settlements.unpaid') }}</n-el>
        <n-el tag="strong" class="summary-value">
          {{ formatMoney(settlementTotals.unpaidTotal) }}
        </n-el>
        <n-el tag="span" class="summary-sub">
          {{ t('settlements.unpaidBillSummary', { n: settlementTotals.unpaidCount }) }}
        </n-el>
      </n-el>
    </n-el>

    <n-el class="settlement-overview">
    <!-- 结算统计 -->
    <n-card :title="t('settlements.settleTitle')" size="small" class="panel-card settle-panel">
      <template #header-extra>
        <n-text depth="3" class="panel-hint">{{ t('settlements.settleHint') }}</n-text>
      </template>
      <n-table :bordered="false" :single-line="true" size="small" class="settle-table">
        <n-el tag="thead">
          <n-el tag="tr">
            <n-el tag="th">{{ t('settlements.member') }}</n-el>
            <n-el tag="th" class="num">{{ t('settlements.totalShare') }}</n-el>
            <n-el tag="th" class="num">{{ t('settlements.paid') }}</n-el>
            <n-el tag="th" class="num">{{ t('settlements.unpaidShare') }}</n-el>
            <n-el tag="th" class="num">{{ t('settlements.balance') }}</n-el>
          </n-el>
        </n-el>
        <n-el tag="tbody">
          <n-el tag="tr" v-for="row in memberRows" :key="row.memberId">
            <n-el tag="td">
              <n-flex align="center" :size="8" :wrap="false">
                <n-avatar
                  round
                  :size="24"
                  class="member-avatar"
                >
                  {{ letter(row.name) }}
                </n-avatar>
                <n-text class="member-name">{{ row.name }}</n-text>
              </n-flex>
            </n-el>
            <n-el tag="td" class="num">
              <n-el class="cell-main">{{ formatMoney(row.totalShare) }}</n-el>
              <n-el tag="span" class="cell-sub">
                {{ t('settlements.paidShareSub', { amount: formatMoney(row.paidShare) }) }}
              </n-el>
            </n-el>
            <n-el tag="td" class="num">
              <n-el class="cell-main">{{ formatMoney(row.paid) }}</n-el>
              <n-el tag="span" class="cell-sub">
                {{ t('settlements.transferSub', { amount: signedMoney(row.netTransfers) }) }}
              </n-el>
            </n-el>
            <n-el tag="td" class="num">
              <n-el class="cell-main" :class="{ 'is-warning': row.unpaidShareCents > 0 }">
                {{ row.unpaidShareCents > 0 ? formatMoney(row.unpaidShare) : '—' }}
              </n-el>
              <n-el v-if="row.unpaidCount > 0" tag="span" class="cell-sub">
                {{ t('settlements.unpaidBillsSub', { n: row.unpaidCount }) }}
              </n-el>
            </n-el>
            <n-el tag="td" class="num">
              <n-text
                :type="
                  balanceClass(row.balance) === 'is-over'
                    ? 'success'
                    : balanceClass(row.balance) === 'is-under'
                      ? 'error'
                      : undefined
                "
                :depth="balanceClass(row.balance) === 'is-settled' ? 3 : undefined"
              >
                {{ balanceText(row.balance) }}
              </n-text>
            </n-el>
          </n-el>
        </n-el>
        <tfoot>
          <n-el tag="tr" class="total-row">
            <n-el tag="td">{{ t('settlements.totalRow') }}</n-el>
            <n-el tag="td" class="num">{{ formatMoney(settlementTotals.total) }}</n-el>
            <n-el tag="td" class="num">{{ formatMoney(settlementTotals.paidTotal) }}</n-el>
            <n-el tag="td" class="num">
              {{
                settlementTotals.unpaidCount > 0
                  ? formatMoney(settlementTotals.unpaidTotal)
                  : '—'
              }}
            </n-el>
            <n-el tag="td" class="num">
              <n-text depth="3">{{ t('settlements.balancedTotal') }}</n-text>
            </n-el>
          </n-el>
        </tfoot>
      </n-table>

      <!-- 移动端：成员结算卡片 -->
      <n-el class="settle-cards">
        <n-el
          v-for="row in memberRows"
          :key="row.memberId"
          class="settle-member-card"
        >
          <n-el class="settle-member-head">
            <n-flex align="center" :size="8" :wrap="false">
              <n-avatar round :size="24" class="member-avatar">
                {{ letter(row.name) }}
              </n-avatar>
              <n-text strong class="member-name">{{ row.name }}</n-text>
            </n-flex>
            <n-text
              strong
              :type="
                balanceClass(row.balance) === 'is-over'
                  ? 'success'
                  : balanceClass(row.balance) === 'is-under'
                    ? 'error'
                    : undefined
              "
              :depth="balanceClass(row.balance) === 'is-settled' ? 3 : undefined"
            >
              {{ balanceText(row.balance) }}
            </n-text>
          </n-el>
          <n-el class="settle-mobile-row">
            <n-el tag="span" class="settle-mobile-label">{{ t('settlements.totalShare') }}</n-el>
            <n-el class="settle-mobile-val">
              <n-el tag="strong">{{ formatMoney(row.totalShare) }}</n-el>
              <n-el tag="span" class="settle-mobile-sub">
                {{ t('settlements.paidShareSub', { amount: formatMoney(row.paidShare) }) }}
              </n-el>
            </n-el>
          </n-el>
          <n-el class="settle-mobile-row">
            <n-el tag="span" class="settle-mobile-label">{{ t('settlements.paid') }}</n-el>
            <n-el class="settle-mobile-val">
              <n-el tag="strong">{{ formatMoney(row.paid) }}</n-el>
              <n-el tag="span" class="settle-mobile-sub">
                {{ t('settlements.transferSub', { amount: signedMoney(row.netTransfers) }) }}
              </n-el>
            </n-el>
          </n-el>
          <n-el class="settle-mobile-row">
            <n-el tag="span" class="settle-mobile-label">{{ t('settlements.unpaidShare') }}</n-el>
            <n-el class="settle-mobile-val">
              <n-el tag="strong" :class="{ 'is-warning': row.unpaidShareCents > 0 }">
                {{ row.unpaidShareCents > 0 ? formatMoney(row.unpaidShare) : '—' }}
              </n-el>
              <n-el tag="span" v-if="row.unpaidCount > 0" class="settle-mobile-sub">
                {{ t('settlements.unpaidBillsSub', { n: row.unpaidCount }) }}
              </n-el>
            </n-el>
          </n-el>
        </n-el>
      </n-el>
      <n-el v-if="settlementTotals.unpaidCount > 0" class="unpaid-notice">
        <n-el class="unpaid-dot" />
        <n-el tag="span">
          {{
            t('settlements.unpaidNotice', {
              n: settlementTotals.unpaidCount,
              amount: formatMoney(settlementTotals.unpaidTotal),
            })
          }}
        </n-el>
      </n-el>
    </n-card>

    <!-- 结算方案 -->
    <n-card :title="t('settlements.planTitle')" size="small" class="panel-card plan-panel">
      <template #header-extra>
        <n-flex align="center" :size="12" wrap>
          <n-text depth="3" class="panel-hint">{{ t('settlements.planHint') }}</n-text>
          <n-button
            v-if="permissions.canWrite && settlePlan.length > 0"
            type="primary"
            @click="showSettleAll = true"
          >
            {{ t('settlements.settleAll') }}
          </n-button>
        </n-flex>
      </template>

      <n-text v-if="settlePlan.length === 0" depth="3" class="plan-settled">
        {{ t('settlements.planSettled') }}
      </n-text>
      <n-list v-else :show-divider="false" class="plan-list">
        <n-list-item
          v-for="(row, index) in settlePlan"
          :key="index"
          class="plan-row"
        >
          <n-flex justify="space-between" align="center" :size="12">
            <n-flex align="center" :size="8" wrap>
              <n-text strong>{{ memberName(row.fromMemberId) }}</n-text>
              <n-text depth="3">→</n-text>
              <n-text strong>{{ memberName(row.toMemberId) }}</n-text>
            </n-flex>
            <n-text strong class="plan-amount">{{ formatMoney(row.amount) }}</n-text>
          </n-flex>
        </n-list-item>
      </n-list>
    </n-card>

    </n-el>

    <!-- 转账记录时间线：按日期分组，同一天转账卡片水平并排、可换行；始终保留今天节点与结算占位 -->
    <n-card
      :title="`${t('settlements.listTitle')} · ${t('settlements.count', { n: ledger.settlements.length })}`"
      size="small"
      class="panel-card timeline-card"
      content-style="padding: 0;"
    >
      <n-el class="timeline-scroll">
      <n-timeline class="settlement-timeline">
        <n-timeline-item
          v-for="group in groupedTransfers"
          :key="group.date"
          :type="groupStatus(group)"
        >
          <template #header>
            <n-el class="day-head">
              <n-el class="day-title-line">
                <n-el tag="span" class="day-date">{{
                  formatDateWithWeekday(group.date, locale)
                }}</n-el>
                <n-tag
                  size="small"
                  round
                  :bordered="false"
                  :type="groupStatus(group)"
                >
                  <n-el class="day-stats">
                    <n-el tag="span">
                      {{ t('settlements.count', { n: group.items.length }) }}
                    </n-el>
                    <n-el tag="span" class="day-stats-sep">·</n-el>
                    <n-el tag="span">{{ t('settlements.dayTotal') }}</n-el>
                    <n-el tag="strong" class="day-total-amount">
                      {{ formatMoney(group.total) }}
                    </n-el>
                  </n-el>
                </n-tag>
              </n-el>
            </n-el>
          </template>

          <n-flex class="day-transfers" wrap :size="12">
            <n-card
              v-for="item in group.items"
              :key="item.id"
              class="transfer-card"
              :bordered="true"
              size="small"
              content-style="display: flex; flex-direction: column; gap: 8px; padding: 14px 14px 12px;"
            >
              <n-el class="transfer-card-head">
                <n-flex class="transfer-flow" align="center" :size="8" wrap>
                  <n-text strong>{{ memberName(item.fromMemberId) }}</n-text>
                  <n-text depth="3">→</n-text>
                  <n-text strong>{{ memberName(item.toMemberId) }}</n-text>
                </n-flex>
                <n-text strong class="transfer-amount">
                  {{ formatMoney(item.amount) }}
                </n-text>
              </n-el>

              <n-el v-if="item.note" tag="p" class="transfer-note">{{ item.note }}</n-el>

              <TimelineAttachments
                v-if="item.attachments.length"
                :attachments="item.attachments"
                @preview="openAttachmentPreview"
              />

              <n-el v-if="permissions.canWrite" class="transfer-card-foot">
                <n-el class="row-actions">
                  <n-button quaternary size="tiny" @click="openEdit(item)">
                    {{ t('common.edit') }}
                  </n-button>
                  <n-button
                    quaternary
                    size="tiny"
                    type="error"
                    @click="confirmDelete(item)"
                  >
                    {{ t('common.delete') }}
                  </n-button>
                </n-el>
              </n-el>
            </n-card>

            <n-card
              v-if="group.date === todayDate && permissions.canWrite"
              class="transfer-add-card"
              :bordered="true"
              content-style="display: flex; flex-direction: column; align-items: center; justify-content: center; gap: 8px; padding: 16px;"
              role="button"
              tabindex="0"
              :aria-label="t('settlements.record')"
              @click="openCreate"
              @keydown.enter="openCreate"
            >
              <n-el class="transfer-add-icon"><PlusIcon :size="20" /></n-el>
              <n-el tag="strong" class="transfer-add-title">
                {{ t('settlements.record') }}
              </n-el>
              <n-el tag="span" class="transfer-add-hint">
                {{ t('settlements.emptyHint') }}
              </n-el>
            </n-card>
          </n-flex>
        </n-timeline-item>
      </n-timeline>
      </n-el>
    </n-card>

    <SettlementFormModal
      v-model:show="showForm"
      :ledger="ledger"
      :settlement="editing"
    />

    <SettleAllModal
      v-model:show="showSettleAll"
      :ledger="ledger"
      :plan="settlePlan"
    />
    <AttachmentPreviewModal
      v-model:show="previewVisible"
      :attachment="previewAttachment"
    />
  </n-el>
</template>

<style scoped>
.settlements-tab {
  display: grid;
  gap: 14px;
}

.timeline-scroll {
  padding: 18px 20px 6px;
}

/* 桌面端：固定结算统计 / 方案，仅转账记录时间线区域滚动 */
@media (min-width: 1366px) {
  .settlements-tab {
    display: flex;
    flex-direction: column;
    flex: 1;
    height: 100%;
    min-height: 0;
  }

  .settlements-tab > .settlement-summary,
  .settlements-tab > .settlement-overview {
    flex-shrink: 0;
  }

  .settlements-tab > .timeline-card {
    flex: 1 1 0;
    min-height: 0;
    display: flex;
    flex-direction: column;
    overflow: hidden;
  }

  .settlements-tab > .timeline-card :deep(.n-card-content) {
    flex: 1;
    min-height: 0;
    padding: 0;
    display: flex;
    flex-direction: column;
    overflow: hidden;
  }

  .settlements-tab .timeline-scroll {
    flex: 1;
    min-height: 0;
    overflow-y: auto;
    overscroll-behavior: contain;
    scrollbar-width: thin;
    scrollbar-color: var(--eb-border) transparent;
  }
}

.settlement-summary {
  display: grid;
  grid-template-columns: repeat(3, minmax(0, 1fr));
  gap: 10px;
}

.summary-item {
  display: flex;
  flex-direction: column;
  gap: 1px;
  min-width: 0;
  padding: 9px 14px;
  border: 1px solid var(--eb-border);
  border-radius: 12px;
  background: var(--eb-surface);
}

.summary-label {
  color: var(--eb-text-tertiary);
  font-size: 11px;
  line-height: 1.3;
}

.summary-value {
  overflow: hidden;
  color: var(--eb-text);
  font-size: 18px;
  font-weight: 700;
  line-height: 1.3;
  letter-spacing: -0.01em;
  font-variant-numeric: tabular-nums;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.summary-sub {
  color: var(--eb-text-tertiary);
  font-size: 11px;
  line-height: 1.3;
}

.summary-item.is-paid .summary-value {
  color: var(--eb-success);
}

.summary-item.is-unpaid {
  border-color: color-mix(in srgb, var(--eb-warning) 38%, var(--eb-border));
  background: color-mix(in srgb, var(--eb-warning) 7%, var(--eb-surface));
}

.summary-item.is-unpaid .summary-value {
  color: color-mix(in srgb, var(--eb-warning) 65%, var(--eb-text));
}

.settlement-overview {
  display: grid;
  grid-template-columns: repeat(2, minmax(0, 1fr));
  gap: 14px;
  align-items: stretch;
}

.settlement-overview > .panel-card {
  min-width: 0;
}

.panel-card {
  border-radius: 14px;
}

.panel-hint {
  font-size: 12px;
}

.num {
  text-align: right;
  font-variant-numeric: tabular-nums;
  white-space: nowrap;
}

.transfers {
  color: var(--eb-text-secondary);
}

.settle-table .cell-main {
  display: block;
  color: var(--eb-text);
  font-variant-numeric: tabular-nums;
}

.settle-table .cell-main.is-warning {
  color: color-mix(in srgb, var(--eb-warning) 65%, var(--eb-text));
  font-weight: 600;
}

.settle-table .cell-sub {
  display: block;
  margin-top: 1px;
  color: var(--eb-text-tertiary);
  font-size: 10.5px;
  line-height: 1.3;
  font-variant-numeric: tabular-nums;
  white-space: nowrap;
}

.settle-table .total-row td {
  border-top: 1px solid var(--eb-border);
  background: var(--eb-surface-soft);
  font-weight: 600;
  font-variant-numeric: tabular-nums;
}

.unpaid-notice {
  display: flex;
  align-items: flex-start;
  gap: 7px;
  margin-top: 10px;
  padding: 8px 10px;
  border-radius: 9px;
  background: color-mix(in srgb, var(--eb-warning) 9%, var(--eb-surface));
  color: var(--eb-text-secondary);
  font-size: 11.5px;
  line-height: 1.5;
}

.unpaid-dot {
  flex-shrink: 0;
  width: 6px;
  height: 6px;
  margin-top: 5px;
  border-radius: 50%;
  background: var(--eb-warning);
}

.member-avatar {
  background-color: var(--eb-primary-soft);
  color: var(--eb-primary-soft-text);
  font-size: 11px;
  font-weight: 600;
  flex-shrink: 0;
}

.member-name {
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}

/* 结算方案 */
.plan-settled {
  display: block;
  padding: 12px 0;
  font-size: 13px;
  text-align: center;
}

.plan-list {
  display: grid;
  gap: 8px;
  background: transparent;
}

.plan-list :deep(.n-list-item) {
  padding: 10px 14px;
  border: 1px solid var(--eb-border);
  border-radius: 10px;
  background: var(--eb-surface-soft);
}

.plan-amount {
  font-size: 15px;
  font-variant-numeric: tabular-nums;
  white-space: nowrap;
}

/* 转账记录时间线 */
.timeline-card {
  border-radius: 14px;
}

.settlement-timeline {
  width: 100%;
}

.settlement-timeline :deep(.n-timeline-item) {
  padding-bottom: 22px;
}

.settlement-timeline :deep(.n-timeline-item:last-child) {
  padding-bottom: 14px;
}

.settlement-timeline :deep(.n-timeline-item-content__title) {
  margin: 0 0 10px;
  width: 100%;
}

.settlement-timeline :deep(.n-timeline-item-content__meta) {
  display: none;
}

.settlement-timeline :deep(.n-timeline-item-timeline__circle) {
  background: var(--day-color, var(--eb-text-tertiary));
  border-color: var(--day-color, var(--eb-text-tertiary));
  box-shadow: 0 0 0 4px
    color-mix(in srgb, var(--day-color, var(--eb-text-tertiary)) 22%, transparent);
}

.settlement-timeline
  :deep(.n-timeline-item--default-type .n-timeline-item-timeline__circle) {
  --day-color: var(--eb-text-tertiary);
}

.settlement-timeline
  :deep(.n-timeline-item--success-type .n-timeline-item-timeline__circle) {
  --day-color: var(--eb-success);
}

.day-head {
  display: flex;
  align-items: center;
  justify-content: flex-start;
  gap: 10px;
  flex-wrap: wrap;
  width: 100%;
}

.day-title-line {
  display: inline-flex;
  align-items: center;
  flex-wrap: wrap;
  gap: 6px;
  min-width: 0;
}

.day-date {
  margin-right: 2px;
  color: var(--eb-text);
  font-size: 14px;
  font-weight: 600;
  line-height: 1.4;
}

.day-stats {
  display: inline-flex;
  align-items: baseline;
  gap: 6px;
}

.day-stats-sep {
  opacity: 0.55;
}

.day-total-amount {
  font-weight: 700;
  font-variant-numeric: tabular-nums;
}

.day-transfers {
  width: 100%;
}

.transfer-card {
  flex: 1 1 280px;
  max-width: 420px;
  min-width: 0;
  border-radius: 12px;
  transition:
    border-color 0.15s ease,
    box-shadow 0.15s ease;
}

.transfer-card:hover {
  border-color: color-mix(in srgb, var(--eb-text-tertiary) 35%, var(--eb-border));
  box-shadow: 0 6px 18px var(--eb-shadow);
}

.transfer-card-head {
  display: flex;
  align-items: flex-start;
  justify-content: space-between;
  gap: 10px;
}

.transfer-flow {
  min-width: 0;
}

.transfer-amount {
  flex-shrink: 0;
  font-size: 17px;
  line-height: 1.4;
  font-variant-numeric: tabular-nums;
  letter-spacing: -0.01em;
}

.transfer-note {
  margin: 0;
  padding: 8px 10px;
  border-left: 2px solid var(--eb-border);
  border-radius: 0 8px 8px 0;
  background: var(--eb-surface-soft);
  color: var(--eb-text-strong);
  font-size: 12px;
  line-height: 1.6;
  white-space: pre-line;
  word-break: break-word;
}

.transfer-card-foot {
  display: flex;
  justify-content: flex-end;
  margin-top: auto;
  padding-top: 8px;
  border-top: 1px solid var(--eb-border-soft);
}

/* 今天节点内的结算占位卡片 */
.transfer-add-card {
  flex: 1 1 280px;
  max-width: 420px;
  min-width: 0;
  min-height: 132px;
  border-style: dashed;
  border-color: var(--eb-border);
  border-radius: 12px;
  background: color-mix(in srgb, var(--eb-surface) 72%, transparent);
  cursor: pointer;
  transition:
    border-color 0.15s ease,
    background 0.15s ease;
}

.transfer-add-card:hover,
.transfer-add-card:focus-visible {
  border-color: color-mix(in srgb, var(--eb-primary) 45%, var(--eb-border));
  background: color-mix(in srgb, var(--eb-primary) 5%, var(--eb-surface));
  outline: none;
}

.transfer-add-icon {
  display: grid;
  place-items: center;
  width: 40px;
  height: 40px;
  border: 1px dashed color-mix(in srgb, var(--eb-primary) 40%, var(--eb-border));
  border-radius: 12px;
  background: var(--eb-primary-soft);
  color: var(--eb-primary-soft-text);
}

.transfer-add-title {
  color: var(--eb-text);
  font-size: 14px;
  font-weight: 600;
}

.transfer-add-hint {
  color: var(--eb-text-tertiary);
  font-size: 12px;
}

/* 移动端成员结算卡片（默认隐藏） */
.settle-cards {
  display: none;
}

.settle-member-card {
  display: grid;
  gap: 7px;
  padding: 10px 12px;
  border: 1px solid var(--eb-border);
  border-radius: 12px;
  background: var(--eb-surface-soft);
}

.settle-member-head {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 10px;
  padding-bottom: 6px;
  border-bottom: 1px solid var(--eb-border-soft);
}

.settle-mobile-row {
  display: flex;
  align-items: flex-start;
  justify-content: space-between;
  gap: 12px;
  font-size: 12px;
}

.settle-mobile-label {
  flex-shrink: 0;
  color: var(--eb-text-secondary);
  line-height: 1.4;
}

.settle-mobile-val {
  display: flex;
  flex-direction: column;
  align-items: flex-end;
  gap: 1px;
  min-width: 0;
  text-align: right;
}

.settle-mobile-val strong {
  color: var(--eb-text);
  font-size: 13px;
  font-weight: 600;
  font-variant-numeric: tabular-nums;
  line-height: 1.35;
}

.settle-mobile-val strong.is-warning {
  color: color-mix(in srgb, var(--eb-warning) 65%, var(--eb-text));
}

.settle-mobile-sub {
  color: var(--eb-text-tertiary);
  font-size: 10.5px;
  font-variant-numeric: tabular-nums;
  line-height: 1.3;
}

@media (max-width: 1100px) {
  .settlement-overview {
    grid-template-columns: 1fr;
  }
}

@media (max-width: 720px) {
  .transfer-card,
  .transfer-add-card {
    flex-basis: 100%;
    max-width: none;
  }

  .settle-table {
    display: none;
  }

  .settle-cards {
    display: grid;
    gap: 8px;
  }

  .settlement-overview {
    gap: 12px;
  }

  .panel-card :deep(.n-card-header) {
    flex-wrap: wrap;
    row-gap: 6px;
  }

  .panel-card :deep(.n-card-header__main) {
    flex: 1 0 100%;
  }

  .panel-card :deep(.n-card-header__extra) {
    width: 100%;
    justify-content: space-between;
  }

  .plan-panel :deep(.n-card-header__extra) {
    flex-wrap: wrap;
    gap: 8px;
  }

  .panel-hint {
    white-space: normal;
    text-align: left;
    line-height: 1.45;
  }
}

@media (max-width: 640px) {
  .settlement-summary {
    grid-template-columns: 1fr;
    gap: 8px;
  }

  .summary-item {
    display: grid;
    grid-template-columns: minmax(0, 1fr) auto;
    align-items: center;
    column-gap: 10px;
    row-gap: 1px;
    padding: 8px 12px;
  }

  .summary-label {
    grid-column: 1;
    grid-row: 1;
  }

  .summary-value {
    grid-column: 2;
    grid-row: 1;
    font-size: 16px;
  }

  .summary-sub {
    grid-column: 1 / -1;
    grid-row: 2;
  }
}
</style>

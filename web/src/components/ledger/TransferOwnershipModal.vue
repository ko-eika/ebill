<script setup lang="ts">
import { computed, reactive, ref, watch } from 'vue'
import { useI18n } from 'vue-i18n'
// 组件由 NaiveUiResolver 按需自动引入，这里只导入 hooks 与类型
import { useMessage, type FormInst, type FormRules, type SelectOption } from 'naive-ui'
import type { DirectoryUser, Ledger } from '@/mock/ledgers'
import { getApiErrorMessage } from '@/api/http'
import { useAuthStore } from '@/stores/auth'
import { useLedgerStore } from '@/stores/ledgers'

const props = defineProps<{
  show: boolean
  ledger: Ledger
}>()

const emit = defineEmits<{
  'update:show': [value: boolean]
  saved: []
}>()

const { t } = useI18n()
const message = useMessage()
const auth = useAuthStore()
const store = useLedgerStore()
const formRef = ref<FormInst | null>(null)
const submitting = ref(false)

const form = reactive({
  userId: null as string | null,
})

const currentOwner = computed(() =>
  props.ledger.members.find((m) => m.role === 'owner'),
)

/** 候选用户：当前登录用户（系统管理员可转回自己）+ 系统用户目录，排除当前所有者 */
const candidates = computed<DirectoryUser[]>(() => {
  const ownerUserId = currentOwner.value?.userId ?? null
  const list: DirectoryUser[] = []
  const me = auth.user
  if (me && me.id !== ownerUserId) {
    list.push({ id: me.id, username: me.username, displayName: me.displayName })
  }
  for (const user of store.directory) {
    if (user.id === ownerUserId) continue
    if (list.some((u) => u.id === user.id)) continue
    list.push(user)
  }
  return list
})

const options = computed<SelectOption[]>(() =>
  candidates.value.map((u) => ({
    label: `${u.displayName} (@${u.username})`,
    value: u.id,
  })),
)

const selected = computed<DirectoryUser | null>(() => {
  if (form.userId == null) return null
  return candidates.value.find((u) => u.id === form.userId) ?? null
})

const hintText = computed(() => {
  const user = selected.value
  if (!user) return ''
  const isMember = props.ledger.members.some((m) => m.userId === user.id)
  return isMember
    ? t('members.transferWillPromote')
    : t('members.transferWillAdd')
})

const rules = computed<FormRules>(() => ({
  userId: [
    {
      required: true,
      type: 'number',
      message: t('members.transferReq'),
      trigger: ['change', 'blur'],
    },
  ],
}))

watch(
  () => props.show,
  (show) => {
    if (!show) return
    form.userId = null
    void store.ensureDirectory().catch((error) => {
      message.error(getApiErrorMessage(error, t('members.errLoad')))
    })
  },
)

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
  const user = selected.value
  if (!user) return

  submitting.value = true
  try {
    await store.transferOwnership(props.ledger.id, user)
    message.success(t('members.transferMsg', { name: user.displayName }))
    emit('saved')
    emit('update:show', false)
  } catch (error) {
    message.error(getApiErrorMessage(error, t('common.errRequest')))
  } finally {
    submitting.value = false
  }
}
</script>

<template>
  <n-modal
    :show="show"
    preset="card"
    :title="t('members.transferTitle')"
    :style="{ width: 'min(460px, calc(100vw - 32px))' }"
    :mask-closable="!submitting"
    :closable="!submitting"
    @update:show="emit('update:show', $event)"
  >
    <n-text depth="3" class="hint">{{ t('members.transferHint') }}</n-text>

    <n-form
      ref="formRef"
      :model="form"
      :rules="rules"
      label-placement="top"
      @keydown.enter="handleEnter"
    >
      <n-form-item :label="t('members.transferNewOwner')" path="userId">
        <n-select
          v-model:value="form.userId"
          class="full-width"
          :options="options"
          :placeholder="t('members.transferNewOwnerPh')"
        />
      </n-form-item>
    </n-form>

    <n-el tag="p" v-if="hintText" class="hint secondary">{{ hintText }}</n-el>

    <template #footer>
      <n-space justify="end" :size="12">
        <n-button :disabled="submitting" @click="close">{{
          t('common.cancel')
        }}</n-button>
        <n-button type="primary" :loading="submitting" @click="handleSubmit">
          {{ t('members.transferConfirm') }}
        </n-button>
      </n-space>
    </template>
  </n-modal>
</template>

<style scoped>
.full-width {
  width: 100%;
}

.hint {
  display: block;
  margin: 0 0 14px;
  color: var(--eb-text-secondary);
  font-size: 12px;
  line-height: 1.6;
}

.hint.secondary {
  margin: 0;
  color: var(--eb-text-tertiary);
}
</style>

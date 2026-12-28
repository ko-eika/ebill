<script setup lang="ts">
import { computed, reactive, ref, watch } from 'vue'
import { useI18n } from 'vue-i18n'
// 组件由 NaiveUiResolver 按需自动引入，这里只导入 hooks 与类型
import { useMessage, type FormInst, type FormRules, type SelectOption } from 'naive-ui'
import type {
  DirectoryUser,
  Ledger,
  LedgerMember,
  LedgerPermission,
} from '@/mock/ledgers'
import { getApiErrorMessage } from '@/api/http'
import { useLedgerStore } from '@/stores/ledgers'

const props = defineProps<{
  show: boolean
  ledger: Ledger
  member: LedgerMember | null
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
  userId: null as string | null,
  permission: 'write' as LedgerPermission,
})

const isEdit = computed(() => props.member !== null)
const isOwnerEdit = computed(() => props.member?.role === 'owner')
const title = computed(() =>
  isEdit.value ? t('members.editTitle') : t('members.addTitle'),
)

const bindOptions = computed<SelectOption[]>(() => {
  const taken = new Set(
    props.ledger.members
      .filter((m) => m.id !== props.member?.id && m.userId != null)
      .map((m) => m.userId),
  )
  return store.directory.filter((u) => !taken.has(u.id)).map((u) => ({
    label: `${u.displayName} (@${u.username})`,
    value: u.id,
  }))
})

const permissionOptions = computed<SelectOption[]>(() => {
  // 所有者权限固定为「所有」，其余成员可选 只读 / 读写 / 管理
  if (isOwnerEdit.value) {
    return [{ label: t('members.permOwner'), value: 'admin' }]
  }
  return [
    { label: t('members.permRead'), value: 'read' },
    { label: t('members.permWrite'), value: 'write' },
    { label: t('members.permAdmin'), value: 'admin' },
  ]
})

function selectedUser(): DirectoryUser | null {
  if (form.userId == null) return null
  return store.directory.find((u) => u.id === form.userId) ?? null
}

const rules = computed<FormRules>(() => ({
  name: [
    {
      validator: () =>
        form.name.trim().length > 0 || new Error(t('members.reqName')),
      trigger: ['input', 'blur'],
    },
  ],
  userId: [
    {
      validator: () => {
        const user = selectedUser()
        if (!user) return true
        const taken = props.ledger.members.some(
          (m) => m.userId === user.id && m.id !== props.member?.id,
        )
        return !taken || new Error(t('members.errBindTaken'))
      },
      trigger: ['change', 'blur'],
    },
  ],
}))

// 选择绑定用户时，若名称为空自动带出该用户的显示名
watch(
  () => form.userId,
  (userId) => {
    if (userId == null) return
    const user = store.directory.find((u) => u.id === userId)
    if (user && !form.name.trim()) {
      form.name = user.displayName
    }
    if (userId != null && isOwnerEdit.value) return
    // 绑定用户后默认给读写权限（若仍为空）
    if (!form.permission) form.permission = 'write'
  },
)

watch(
  () => props.show,
  (show) => {
    if (!show) return
    void store.ensureDirectory().catch((error) => {
      message.error(getApiErrorMessage(error, t('members.errLoad')))
    })
    const member = props.member
    if (member) {
      form.name = member.name
      form.userId = member.userId ?? null
      form.permission = member.permission
      return
    }
    form.name = ''
    form.userId = null
    form.permission = 'write'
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

  submitting.value = true
  try {
    const input = {
      name: form.name.trim(),
      userId: form.userId,
      permission: form.permission,
    }
    try {
      if (props.member) {
        await store.updateMember(props.ledger.id, props.member.id, input)
        message.success(t('members.msgUpdated'))
      } else {
        await store.addMember(props.ledger.id, input)
        message.success(t('members.msgAdded'))
      }
      emit('saved')
      emit('update:show', false)
    } catch (error) {
      message.error(getApiErrorMessage(error, t('members.errSave')))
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
    :style="{ width: 'min(460px, calc(100vw - 32px))' }"
    :mask-closable="!submitting"
    :closable="!submitting"
    @update:show="emit('update:show', $event)"
  >
    <n-form
      ref="formRef"
      :model="form"
      :rules="rules"
      label-placement="top"
      @keydown.enter="handleEnter"
    >
      <n-form-item :label="t('members.name')" path="name">
        <n-input
          v-model:value="form.name"
          :placeholder="t('members.namePh')"
          :maxlength="20"
        />
      </n-form-item>

      <n-form-item :label="t('members.bindUser')" path="userId">
        <n-select
          v-model:value="form.userId"
          class="full-width"
          clearable
          :disabled="isOwnerEdit"
          :options="bindOptions"
          :placeholder="t('members.bindUserPh')"
        />
      </n-form-item>
      <n-text depth="3" class="hint">
        {{ isOwnerEdit ? t('members.ownerEditHint') : t('members.bindHint') }}
      </n-text>

      <n-form-item :label="t('members.permission')">
        <n-select
          v-model:value="form.permission"
          class="full-width"
          :disabled="isOwnerEdit || form.userId == null"
          :options="permissionOptions"
        />
      </n-form-item>
      <n-text v-if="!isOwnerEdit" depth="3" class="hint">{{ t('members.permHint') }}</n-text>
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

.hint {
  display: block;
  margin: -10px 0 14px;
  color: var(--eb-text-tertiary);
  font-size: 12px;
  line-height: 1.6;
}

</style>

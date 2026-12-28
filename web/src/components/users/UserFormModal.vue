<script setup lang="ts">
import { computed, reactive, ref, watch } from 'vue'
import { useI18n } from 'vue-i18n'
// 组件由 NaiveUiResolver 按需自动引入，这里只导入 hooks 与类型
import { useMessage, type FormInst, type FormRules, type SelectOption } from 'naive-ui'
import type { UserRole } from '@/api/auth'
import { getApiErrorMessage } from '@/api/http'
import {
  createUser,
  updateUser,
  type ManagedUser,
} from '@/api/users'

const props = defineProps<{
  show: boolean
  user: ManagedUser | null
  isSelf: boolean
}>()

const emit = defineEmits<{
  'update:show': [value: boolean]
  saved: []
}>()

const { t } = useI18n()
const message = useMessage()
const formRef = ref<FormInst | null>(null)
const submitting = ref(false)
const errorMessage = ref('')

const form = reactive({
  username: '',
  displayName: '',
  password: '',
  role: 'user' as UserRole,
})

const isEdit = computed(() => props.user !== null)
const title = computed(() =>
  isEdit.value ? t('users.formTitleEdit') : t('users.formTitleCreate'),
)

const roleOptions = computed<SelectOption[]>(() => [
  { label: t('users.roleUser'), value: 'user' },
  { label: t('users.roleAdmin'), value: 'admin' },
])

const rules = computed<FormRules>(() => ({
  username: [
    { required: true, message: t('validation.reqUsername'), trigger: ['input', 'blur'] },
    ...(isEdit.value
      ? []
      : [
          {
            min: 2,
            max: 32,
            message: t('validation.lenUsername'),
            trigger: ['input', 'blur'],
          },
        ]),
  ],
  password: isEdit.value
    ? []
    : [
        { required: true, message: t('validation.reqPassword'), trigger: ['input', 'blur'] },
        { min: 8, message: t('validation.minPassword'), trigger: ['input', 'blur'] },
      ],
}))

watch(
  () => props.show,
  (show) => {
    if (!show) {
      return
    }
    errorMessage.value = ''
    form.username = props.user?.username ?? ''
    form.displayName = props.user?.displayName ?? ''
    form.password = ''
    form.role = props.user?.role ?? 'user'
  },
)

function close() {
  if (!submitting.value) {
    emit('update:show', false)
  }
}

function handleEnter(event: KeyboardEvent) {
  // 中文输入法确认候选词时也会触发 Enter
  if (event.isComposing || event.keyCode === 229) {
    return
  }
  event.preventDefault()
  void handleSubmit()
}

async function handleSubmit() {
  errorMessage.value = ''

  try {
    await formRef.value?.validate()
  } catch {
    return
  }

  submitting.value = true
  try {
    if (props.user) {
      const payload: { displayName?: string; role?: UserRole } = {}
      const displayName = form.displayName.trim()

      if (displayName && displayName !== props.user.displayName) {
        payload.displayName = displayName
      }
      if (!props.isSelf && form.role !== props.user.role) {
        payload.role = form.role
      }

      if (Object.keys(payload).length === 0) {
        emit('update:show', false)
        return
      }

      await updateUser(props.user.id, payload)
      message.success(t('users.msgUpdated'))
    } else {
      await createUser({
        username: form.username.trim(),
        displayName: form.displayName.trim() || undefined,
        password: form.password,
        role: form.role,
      })
      message.success(t('users.msgCreated'))
    }

    emit('saved')
    emit('update:show', false)
  } catch (error) {
    errorMessage.value = getApiErrorMessage(
      error,
      isEdit.value ? t('users.errSave') : t('users.errCreate'),
    )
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
    :style="{ width: 'min(480px, calc(100vw - 32px))' }"
    :mask-closable="!submitting"
    :closable="!submitting"
    @update:show="emit('update:show', $event)"
  >
    <n-alert
      v-if="errorMessage"
      type="error"
      :bordered="false"
      class="alert"
    >
      {{ errorMessage }}
    </n-alert>

    <n-form
      ref="formRef"
      :model="form"
      :rules="rules"
      label-placement="top"
      @keydown.enter="handleEnter"
    >
      <n-form-item :label="t('users.formUsername')" path="username">
        <n-input
          v-model:value="form.username"
          :disabled="isEdit"
          :placeholder="t('auth.usernamePh')"
          :maxlength="32"
        />
      </n-form-item>

      <n-form-item :label="t('users.formDisplayName')" path="displayName">
        <n-input
          v-model:value="form.displayName"
          :placeholder="t('users.formDisplayNamePh')"
          :maxlength="32"
        />
      </n-form-item>

      <n-form-item v-if="!isEdit" :label="t('users.formInitialPassword')" path="password">
        <n-input
          v-model:value="form.password"
          type="password"
          show-password-on="click"
          :placeholder="t('auth.passwordPhSetup')"
        />
      </n-form-item>

      <n-form-item :label="t('users.formRole')" path="role">
        <n-select
          v-model:value="form.role"
          :options="roleOptions"
          :disabled="isSelf"
        />
      </n-form-item>

      <n-el tag="p" v-if="isSelf" class="hint">{{ t('users.formSelfRoleHint') }}</n-el>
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
.alert {
  margin-bottom: 16px;
}

.hint {
  margin: 0;
  color: var(--eb-text-tertiary);
  font-size: 12px;
}

</style>

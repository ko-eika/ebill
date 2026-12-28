<script setup lang="ts">
import { computed, reactive, ref, watch } from 'vue'
import { useI18n } from 'vue-i18n'
// 组件由 NaiveUiResolver 按需自动引入，这里只导入 hooks 与类型
import { useMessage, type FormInst, type FormRules } from 'naive-ui'
import { getApiErrorMessage } from '@/api/http'
import { useAuthStore } from '@/stores/auth'

const props = defineProps<{
  show: boolean
}>()

const emit = defineEmits<{
  'update:show': [value: boolean]
}>()

const { t } = useI18n()
const message = useMessage()
const auth = useAuthStore()
const formRef = ref<FormInst | null>(null)
const submitting = ref(false)
const errorMessage = ref('')

const form = reactive({
  displayName: '',
  currentPassword: '',
  newPassword: '',
  confirmPassword: '',
})

const roleLabel = computed(() =>
  auth.isAdmin ? t('layout.roleAdmin') : t('layout.roleUser'),
)

// 任一密码框有内容即视为要改密（三个密码字段联动校验）
const passwordTouched = computed(
  () => !!(form.currentPassword || form.newPassword || form.confirmPassword),
)

const rules = computed<FormRules>(() => {
  const rules: FormRules = {
    displayName: [
      {
        validator: () =>
          form.displayName.trim().length > 0 ||
          new Error(t('profile.reqDisplayName')),
        trigger: ['input', 'blur'],
      },
    ],
  }
  if (!passwordTouched.value) {
    return rules
  }
  return {
    ...rules,
    currentPassword: [
      { required: true, message: t('validation.reqPassword'), trigger: ['input', 'blur'] },
    ],
    newPassword: [
      { required: true, message: t('validation.reqNewPassword'), trigger: ['input', 'blur'] },
      { min: 8, message: t('validation.minPassword'), trigger: ['input', 'blur'] },
    ],
    confirmPassword: [
      { required: true, message: t('validation.reqNewConfirm'), trigger: ['input', 'blur'] },
      {
        validator: () =>
          form.confirmPassword === form.newPassword ||
          new Error(t('validation.mismatch')),
        trigger: ['input', 'blur'],
      },
    ],
  }
})

watch(
  () => props.show,
  (show) => {
    if (!show) {
      return
    }
    errorMessage.value = ''
    form.displayName = auth.displayName
    form.currentPassword = ''
    form.newPassword = ''
    form.confirmPassword = ''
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

  const displayName = form.displayName.trim()
  const displayNameChanged = displayName !== auth.displayName
  const passwordChanging = passwordTouched.value

  if (!displayNameChanged && !passwordChanging) {
    emit('update:show', false)
    return
  }

  submitting.value = true
  try {
    if (displayNameChanged) {
      await auth.updateProfile(displayName)
      message.success(t('profile.msgSaved'))
    }
    if (passwordChanging) {
      await auth.changePassword(form.currentPassword, form.newPassword)
      message.success(t('profile.msgPasswordChanged'))
    }
    emit('update:show', false)
  } catch (error) {
    errorMessage.value = getApiErrorMessage(error, t('profile.errSave'))
  } finally {
    submitting.value = false
  }
}
</script>

<template>
  <n-modal
    :show="show"
    preset="card"
    :title="t('profile.title')"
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
      <n-form-item :label="t('profile.username')">
        <n-input :value="auth.user?.username ?? ''" disabled />
      </n-form-item>

      <n-form-item :label="t('profile.role')">
        <n-input :value="roleLabel" disabled />
      </n-form-item>

      <n-form-item :label="t('profile.displayName')" path="displayName">
        <n-input
          v-model:value="form.displayName"
          :placeholder="t('profile.displayNamePh')"
          :maxlength="32"
        />
      </n-form-item>

      <n-divider class="divider">{{ t('profile.passwordSection') }}</n-divider>
      <n-el tag="p" class="hint">{{ t('profile.passwordHint') }}</n-el>

      <n-form-item :label="t('profile.currentPassword')" path="currentPassword">
        <n-input
          v-model:value="form.currentPassword"
          type="password"
          show-password-on="click"
          :placeholder="t('profile.currentPasswordPh')"
        />
      </n-form-item>

      <n-form-item :label="t('profile.newPassword')" path="newPassword">
        <n-input
          v-model:value="form.newPassword"
          type="password"
          show-password-on="click"
          :placeholder="t('auth.passwordPhSetup')"
        />
      </n-form-item>

      <n-form-item :label="t('profile.confirmPassword')" path="confirmPassword">
        <n-input
          v-model:value="form.confirmPassword"
          type="password"
          show-password-on="click"
          :placeholder="t('validation.reqNewConfirm')"
        />
      </n-form-item>
    </n-form>

    <template #footer>
      <n-space justify="end" :size="12">
        <n-button :disabled="submitting" @click="close">{{
          t('common.cancel')
        }}</n-button>
        <n-button type="primary" :loading="submitting" @click="handleSubmit">
          {{ t('common.save') }}
        </n-button>
      </n-space>
    </template>
  </n-modal>
</template>

<style scoped>
.alert {
  margin-bottom: 16px;
}

.divider {
  margin: 8px 0 12px;
  font-size: 13px;
  color: var(--eb-text-secondary);
}

.hint {
  margin: 0 0 12px;
  color: var(--eb-text-tertiary);
  font-size: 12px;
  line-height: 1.6;
}

</style>

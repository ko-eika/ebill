<script setup lang="ts">
import { computed, reactive, ref, watch } from 'vue'
import { useI18n } from 'vue-i18n'
// 组件由 NaiveUiResolver 按需自动引入，这里只导入类型
import { type FormInst, type FormRules } from 'naive-ui'
import { getApiErrorMessage } from '@/api/http'
import { resetUserPassword, type ManagedUser } from '@/api/users'

const props = defineProps<{
  show: boolean
  user: ManagedUser | null
}>()

const emit = defineEmits<{
  'update:show': [value: boolean]
  saved: []
}>()

const { t } = useI18n()
const formRef = ref<FormInst | null>(null)
const submitting = ref(false)
const errorMessage = ref('')

const form = reactive({
  password: '',
  confirmPassword: '',
})

const rules = computed<FormRules>(() => ({
  password: [
    { required: true, message: t('validation.reqNewPassword'), trigger: ['input', 'blur'] },
    { min: 8, message: t('validation.minPassword'), trigger: ['input', 'blur'] },
  ],
  confirmPassword: [
    { required: true, message: t('validation.reqNewConfirm'), trigger: ['input', 'blur'] },
    {
      validator: () =>
        form.confirmPassword === form.password ||
        new Error(t('validation.mismatch')),
      trigger: ['input', 'blur'],
    },
  ],
}))

watch(
  () => props.show,
  (show) => {
    if (show) {
      errorMessage.value = ''
      form.password = ''
      form.confirmPassword = ''
    }
  },
)

function close() {
  if (!submitting.value) {
    emit('update:show', false)
  }
}

function handleEnter(event: KeyboardEvent) {
  if (event.isComposing || event.keyCode === 229) {
    return
  }
  event.preventDefault()
  void handleSubmit()
}

async function handleSubmit() {
  if (!props.user) {
    return
  }

  errorMessage.value = ''
  try {
    await formRef.value?.validate()
  } catch {
    return
  }

  submitting.value = true
  try {
    await resetUserPassword(props.user.id, form.password)
    emit('saved')
    emit('update:show', false)
  } catch (error) {
    errorMessage.value = getApiErrorMessage(error, t('users.resetErr'))
  } finally {
    submitting.value = false
  }
}
</script>

<template>
  <n-modal
    :show="show"
    preset="card"
    :title="t('users.resetTitle')"
    :style="{ width: 'min(440px, calc(100vw - 32px))' }"
    :mask-closable="!submitting"
    :closable="!submitting"
    @update:show="emit('update:show', $event)"
  >
    <n-el tag="p" class="target">
      {{
        user
          ? t('users.resetTarget', { name: user.displayName })
          : t('users.resetTitle')
      }}
    </n-el>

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
      <n-form-item :label="t('users.resetNewPassword')" path="password">
        <n-input
          v-model:value="form.password"
          type="password"
          show-password-on="click"
          :placeholder="t('auth.passwordPhSetup')"
        />
      </n-form-item>

      <n-form-item :label="t('users.resetNewConfirm')" path="confirmPassword">
        <n-input
          v-model:value="form.confirmPassword"
          type="password"
          show-password-on="click"
          :placeholder="t('users.resetNewConfirmPh')"
        />
      </n-form-item>
    </n-form>

    <template #footer>
      <n-space justify="end" :size="12">
        <n-button :disabled="submitting" @click="close">{{
          t('common.cancel')
        }}</n-button>
        <n-button type="primary" :loading="submitting" @click="handleSubmit">
          {{ t('users.resetConfirm') }}
        </n-button>
      </n-space>
    </template>
  </n-modal>
</template>

<style scoped>
.target {
  margin: 0 0 16px;
  color: var(--eb-text-secondary);
  font-size: 13px;
  line-height: 1.7;
}

.alert {
  margin-bottom: 16px;
}

</style>

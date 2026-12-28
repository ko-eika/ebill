<script setup lang="ts">
import { computed, onMounted, reactive, ref } from 'vue'
import { useI18n } from 'vue-i18n'
import { useRoute, useRouter } from 'vue-router'
// 组件（NAlert/NButton/…）由 NaiveUiResolver 按需自动引入，这里只导入 hooks 与类型
import { useMessage, type FormInst, type FormRules } from 'naive-ui'
import { fetchAuthStatus } from '@/api/auth'
import { getApiErrorMessage } from '@/api/http'
import { useAuthStore } from '@/stores/auth'

const { t } = useI18n()
const auth = useAuthStore()
const route = useRoute()
const router = useRouter()
const message = useMessage()

const mode = ref<'login' | 'setup'>('login')
const statusLoading = ref(true)
const statusError = ref('')
const formError = ref('')
const formRef = ref<FormInst | null>(null)

const form = reactive({
  username: '',
  displayName: '',
  password: '',
  confirmPassword: '',
})

const isSetup = computed(() => mode.value === 'setup')

const rules = computed<FormRules>(() => ({
  username: [
    { required: true, message: t('validation.reqUsername'), trigger: ['input', 'blur'] },
    ...(isSetup.value
      ? [{ min: 2, max: 32, message: t('validation.lenUsername'), trigger: ['input', 'blur'] }]
      : []),
  ],
  password: [
    { required: true, message: t('validation.reqPassword'), trigger: ['input', 'blur'] },
    ...(isSetup.value
      ? [{ min: 8, message: t('validation.minPassword'), trigger: ['input', 'blur'] }]
      : []),
  ],
  confirmPassword: isSetup.value
    ? [
        { required: true, message: t('validation.reqConfirm'), trigger: ['input', 'blur'] },
        {
          validator: () =>
            form.confirmPassword === form.password ||
            new Error(t('validation.mismatch')),
          trigger: ['input', 'blur'],
        },
      ]
    : [],
}))

async function loadStatus() {
  statusLoading.value = true
  statusError.value = ''
  try {
    const status = await fetchAuthStatus()
    mode.value = status.initialized ? 'login' : 'setup'
  } catch (error) {
    statusError.value = getApiErrorMessage(error, t('auth.errStatus'))
  } finally {
    statusLoading.value = false
  }
}

async function handleFormEnter(event: KeyboardEvent) {
  // 中文输入法确认候选词时也会触发 Enter，不能当成表单提交
  if (event.isComposing || event.keyCode === 229) {
    return
  }
  event.preventDefault()
  void handleSubmit()
}

async function handleSubmit() {
  formError.value = ''

  try {
    await formRef.value?.validate()
  } catch {
    return
  }

  const username = form.username.trim()
  const displayName = form.displayName.trim()

  try {
    if (isSetup.value) {
      await auth.setup({
        username,
        displayName: displayName || undefined,
        password: form.password,
      })
      message.success(t('auth.successSetup'))
    } else {
      await auth.login(username, form.password)
      message.success(t('auth.successLogin'))
    }

    const redirect =
      typeof route.query.redirect === 'string' ? route.query.redirect : '/'
    await router.replace(redirect)
  } catch (error) {
    formError.value = getApiErrorMessage(
      error,
      isSetup.value ? t('auth.errSetup') : t('auth.errLogin'),
    )
  }
}

onMounted(loadStatus)
</script>

<template>
  <n-el class="auth-page">
    <n-el class="auth-shell">
      <n-el class="auth-brand">
        <!-- 品牌字标与 public/logo.svg 同源 -->
        <n-el tag="span" class="brand-mark" aria-hidden="true">
          <svg viewBox="0 0 64 64" xmlns="http://www.w3.org/2000/svg" fill="none">
            <path
              d="M22.5 20.5h19M22.5 32h15M22.5 43.5h19M22.5 20.5v23"
              stroke="currentColor"
              stroke-width="7.5"
              stroke-linecap="round"
            />
          </svg>
        </n-el>
        <n-el class="brand-text">
          <n-el tag="strong">EikaBill</n-el>
          <n-el tag="span">{{ t('app') }}</n-el>
        </n-el>
      </n-el>

      <n-card class="auth-card" :bordered="false">
        <template #header>
          <n-el class="card-header">
            <n-el tag="h1">{{ isSetup ? t('auth.setupTitle') : t('auth.welcomeBack') }}</n-el>
            <n-el tag="p">{{ isSetup ? t('auth.setupSub') : t('auth.welcomeSub') }}</n-el>
          </n-el>
        </template>

        <n-spin :show="statusLoading">
          <n-el class="card-body">
            <n-alert
              v-if="statusError"
              type="error"
              :bordered="false"
              class="alert"
            >
              <n-el class="alert-row">
                <n-el tag="span">{{ statusError }}</n-el>
                <n-button text type="error" @click="loadStatus">{{
                  t('common.retry')
                }}</n-button>
              </n-el>
            </n-alert>

            <n-alert
              v-if="formError"
              type="error"
              :bordered="false"
              class="alert"
            >
              {{ formError }}
            </n-alert>

            <n-form
              ref="formRef"
              :model="form"
              :rules="rules"
              label-placement="top"
              size="large"
              @keydown.enter="handleFormEnter"
            >
              <n-form-item :label="t('auth.username')" path="username">
                <n-input
                  v-model:value="form.username"
                  :placeholder="t('auth.usernamePh')"
                  :maxlength="32"
                />
              </n-form-item>

              <n-form-item
                v-if="isSetup"
                :label="t('auth.displayName')"
                path="displayName"
              >
                <n-input
                  v-model:value="form.displayName"
                  :placeholder="t('auth.displayNamePh')"
                  :maxlength="32"
                />
              </n-form-item>

              <n-form-item :label="t('auth.password')" path="password">
                <n-input
                  v-model:value="form.password"
                  type="password"
                  show-password-on="click"
                  :placeholder="
                    isSetup ? t('auth.passwordPhSetup') : t('auth.passwordPhLogin')
                  "
                />
              </n-form-item>

              <n-form-item
                v-if="isSetup"
                :label="t('auth.confirmPassword')"
                path="confirmPassword"
              >
                <n-input
                  v-model:value="form.confirmPassword"
                  type="password"
                  show-password-on="click"
                  :placeholder="t('auth.confirmPasswordPh')"
                />
              </n-form-item>

              <n-button
                type="primary"
                block
                size="large"
                :loading="auth.submitting"
                :disabled="statusLoading || !!statusError"
                @click="handleSubmit"
              >
                {{ isSetup ? t('auth.setupButton') : t('auth.loginButton') }}
              </n-button>
            </n-form>

            <n-el tag="p" v-if="isSetup" class="hint">{{ t('auth.setupHint') }}</n-el>
          </n-el>
        </n-spin>
      </n-card>

      <n-el tag="p" class="auth-footer">{{ t('auth.footer') }}</n-el>
    </n-el>
  </n-el>
</template>

<style scoped>
.auth-page {
  display: grid;
  place-items: center;
  min-height: 100vh;
  min-height: 100dvh;
  padding: 24px;
  background:
    radial-gradient(
      1200px 600px at 15% 10%,
      color-mix(in srgb, var(--eb-primary) 16%, transparent),
      transparent 60%
    ),
    radial-gradient(
      900px 500px at 85% 90%,
      color-mix(in srgb, var(--eb-primary-hover) 10%, transparent),
      transparent 60%
    ),
    var(--eb-bg);
}

.auth-shell {
  display: flex;
  flex-direction: column;
  gap: 20px;
  width: 100%;
  max-width: 420px;
}

.auth-brand {
  display: flex;
  align-items: center;
  justify-content: center;
  gap: 12px;
}

.brand-mark {
  display: grid;
  place-items: center;
  width: 44px;
  height: 44px;
  border-radius: 14px;
  background: var(--eb-brand-gradient);
  color: #fff;
  box-shadow: 0 8px 20px color-mix(in srgb, var(--eb-primary) 30%, transparent);
}

.brand-mark svg {
  width: 60%;
  height: 60%;
}

.brand-text {
  display: flex;
  flex-direction: column;
  line-height: 1.25;
}

.brand-text strong {
  font-size: 18px;
  letter-spacing: -0.01em;
}

.brand-text span {
  font-size: 12px;
  color: var(--eb-text-secondary);
}

.auth-card {
  border-radius: 18px;
  box-shadow: 0 20px 45px var(--eb-shadow);
}

.card-header h1 {
  margin: 0;
  font-size: 24px;
  letter-spacing: -0.02em;
}

.card-header p {
  margin: 6px 0 0;
  color: var(--eb-text-secondary);
  font-size: 13px;
}

.card-body {
  display: flex;
  flex-direction: column;
}

.alert {
  margin-bottom: 16px;
}

.alert-row {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 12px;
}

.hint {
  margin: 16px 0 0;
  color: var(--eb-text-tertiary);
  font-size: 12px;
  line-height: 1.6;
}

.auth-footer {
  margin: 0;
  text-align: center;
  color: var(--eb-text-tertiary);
  font-size: 12px;
}

@media (max-width: 480px) {
  .auth-page {
    align-items: start;
    padding: 16px;
    padding-top: 8vh;
  }

  .auth-card {
    border-radius: 14px;
  }

  .card-header h1 {
    font-size: 21px;
  }
}
</style>

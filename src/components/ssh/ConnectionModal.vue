<template>
  <div class="modal-overlay" @click.self="$emit('close')">
    <div class="modal-dialog">
      <div class="modal-header">
        <h3>{{ isEdit ? '编辑连接' : '添加远程连接' }}</h3>
        <button class="modal-close" @click="$emit('close')">
          <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2"><line x1="18" y1="6" x2="6" y2="18"/><line x1="6" y1="6" x2="18" y2="18"/></svg>
        </button>
      </div>

      <div class="modal-body">
        <!-- 基本信息 -->
        <div class="form-row">
          <div class="form-group flex-1">
            <label>连接名称</label>
            <input v-model="form.name" type="text" placeholder="My Server" />
          </div>
        </div>

        <div class="form-row two-col">
          <div class="form-group flex-2">
            <label>主机地址</label>
            <input v-model="form.host" type="text" placeholder="192.168.1.100" />
          </div>
          <div class="form-group flex-1">
            <label>端口</label>
            <input v-model.number="form.port" type="number" placeholder="22" min="1" max="65535" />
          </div>
        </div>

        <div class="form-row">
          <div class="form-group flex-1">
            <label>用户名</label>
            <input v-model="form.username" type="text" placeholder="root" />
          </div>
        </div>

        <!-- 认证方式 -->
        <div class="form-row">
          <div class="form-group flex-1">
            <label>认证方式</label>
            <div class="auth-tabs">
              <button
                v-for="opt in authOptions"
                :key="opt.value"
                class="auth-tab"
                :class="{ active: form.authType === opt.value }"
                @click="form.authType = opt.value"
              >
                {{ opt.label }}
              </button>
            </div>
          </div>
        </div>

        <!-- 密码认证 -->
        <div v-if="form.authType === 'password'" class="form-row">
          <div class="form-group flex-1">
            <label>密码</label>
            <input v-model="form.password" type="password" placeholder="输入密码" />
          </div>
        </div>

        <!-- 私钥认证 -->
        <template v-if="form.authType === 'privateKey'">
          <div class="form-row">
            <div class="form-group flex-1">
              <label>私钥文件路径</label>
              <div class="input-with-btn">
                <input v-model="form.privateKeyPath" type="text" placeholder="~/.ssh/id_rsa" />
                <button class="browse-btn" @click="selectKeyFile">浏览</button>
              </div>
            </div>
          </div>
          <div class="form-row">
            <div class="form-group flex-1">
              <label>密码短语 (可选)</label>
              <input v-model="form.passphrase" type="password" placeholder="Passphrase" />
            </div>
          </div>
        </template>

        <!-- Agent 认证 -->
        <div v-if="form.authType === 'agent'" class="form-row">
          <div class="form-info">
            <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.5" width="16" height="16"><circle cx="12" cy="12" r="10"/><path d="M12 16v-4"/><path d="M12 8h.01"/></svg>
            <span>使用 SSH Agent 进行认证，请确保 ssh-agent 已运行并添加了密钥。</span>
          </div>
        </div>

        <!-- 错误信息 -->
        <div v-if="errorMsg" class="form-error">
          <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" width="14" height="14"><circle cx="12" cy="12" r="10"/><line x1="15" y1="9" x2="9" y2="15"/><line x1="9" y1="9" x2="15" y2="15"/></svg>
          {{ errorMsg }}
        </div>
      </div>

      <div class="modal-footer">
        <button class="btn-cancel" @click="$emit('close')">取消</button>
        <button class="btn-save" :disabled="!isValid || saving" @click="handleSave">
          {{ saving ? '保存中...' : (isEdit ? '保存' : '添加') }}
        </button>
      </div>
    </div>
  </div>
</template>

<script setup lang="ts">
import { ref, reactive, computed } from 'vue'

const props = defineProps<{
  editData?: {
    id: string
    name: string
    host: string
    port: number
    username: string
    authType: 'password' | 'privateKey' | 'agent'
    password?: string
    privateKeyPath?: string
    passphrase?: string
  }
}>()

const emit = defineEmits<{
  close: []
  save: [data: {
    id?: string
    name: string
    host: string
    port: number
    username: string
    authType: 'password' | 'privateKey' | 'agent'
    password?: string
    privateKeyPath?: string
    passphrase?: string
  }]
}>()

const isEdit = !!props.editData
const saving = ref(false)
const errorMsg = ref('')

const form = reactive({
  name: props.editData?.name || '',
  host: props.editData?.host || '',
  port: props.editData?.port || 22,
  username: props.editData?.username || '',
  authType: props.editData?.authType || 'password' as 'password' | 'privateKey' | 'agent',
  password: props.editData?.password || '',
  privateKeyPath: props.editData?.privateKeyPath || '',
  passphrase: props.editData?.passphrase || '',
})

const authOptions = [
  { value: 'password' as const, label: '密码' },
  { value: 'privateKey' as const, label: '私钥' },
  { value: 'agent' as const, label: 'Agent' },
]

const isValid = computed(() => {
  return form.host.trim() !== '' && form.username.trim() !== '' && form.port > 0
})

async function selectKeyFile() {
  // 使用 Electron dialog 选择文件
  const api = window.electronAPI as any
  if (api?.fsSelectFile) {
    const path = await api.fsSelectFile()
    if (path) form.privateKeyPath = path
  }
}

function handleSave() {
  errorMsg.value = ''

  if (!form.host.trim()) {
    errorMsg.value = '请输入主机地址'
    return
  }
  if (!form.username.trim()) {
    errorMsg.value = '请输入用户名'
    return
  }
  if (form.authType === 'password' && !form.password) {
    errorMsg.value = '请输入密码'
    return
  }
  if (form.authType === 'privateKey' && !form.privateKeyPath) {
    errorMsg.value = '请选择私钥文件'
    return
  }

  saving.value = true
  emit('save', {
    ...(isEdit ? { id: props.editData!.id } : {}),
    name: form.name || `${form.username}@${form.host}`,
    host: form.host,
    port: form.port,
    username: form.username,
    authType: form.authType,
    password: form.authType === 'password' ? form.password : undefined,
    privateKeyPath: form.authType === 'privateKey' ? form.privateKeyPath : undefined,
    passphrase: form.authType === 'privateKey' ? form.passphrase : undefined,
  })
  saving.value = false
}
</script>

<style scoped>
.modal-overlay {
  position: fixed;
  inset: 0;
  background: rgba(0, 0, 0, 0.6);
  display: flex;
  align-items: center;
  justify-content: center;
  z-index: 1000;
  backdrop-filter: blur(2px);
}

.modal-dialog {
  width: 440px;
  max-height: 80vh;
  background: var(--bg-elevated);
  border: 1px solid var(--border-default);
  border-radius: var(--radius-lg);
  box-shadow: var(--shadow-lg);
  display: flex;
  flex-direction: column;
  overflow: hidden;
}

.modal-header {
  height: 44px;
  display: flex;
  align-items: center;
  justify-content: space-between;
  padding: 0 16px;
  border-bottom: 1px solid var(--border-subtle);
  flex-shrink: 0;
}

.modal-header h3 {
  font-size: 13px;
  font-weight: 600;
  color: var(--text-primary);
}

.modal-close {
  width: 24px;
  height: 24px;
  display: flex;
  align-items: center;
  justify-content: center;
  border: none;
  background: transparent;
  color: var(--text-tertiary);
  cursor: pointer;
  border-radius: var(--radius-sm);
}

.modal-close:hover {
  background: var(--bg-hover);
  color: var(--text-secondary);
}

.modal-close svg {
  width: 14px;
  height: 14px;
}

.modal-body {
  padding: 16px;
  overflow-y: auto;
  display: flex;
  flex-direction: column;
  gap: 12px;
}

.form-row {
  display: flex;
  gap: 12px;
}

.form-row.two-col {
  gap: 12px;
}

.form-group {
  display: flex;
  flex-direction: column;
  gap: 4px;
}

.form-group.flex-1 { flex: 1; }
.form-group.flex-2 { flex: 2; }

.form-group label {
  font-size: 11px;
  font-weight: 600;
  color: var(--text-secondary);
  text-transform: uppercase;
  letter-spacing: 0.3px;
}

.form-group input {
  height: 32px;
  padding: 0 10px;
  background: var(--bg-base);
  border: 1px solid var(--border-default);
  border-radius: var(--radius-sm);
  color: var(--text-primary);
  font-size: 13px;
  font-family: var(--font-sans);
  outline: none;
  transition: border-color var(--transition-fast);
}

.form-group input:focus {
  border-color: var(--accent-blue);
}

.form-group input::placeholder {
  color: var(--text-tertiary);
}

.auth-tabs {
  display: flex;
  gap: 2px;
  background: var(--bg-base);
  border: 1px solid var(--border-default);
  border-radius: var(--radius-sm);
  padding: 2px;
}

.auth-tab {
  flex: 1;
  height: 28px;
  display: flex;
  align-items: center;
  justify-content: center;
  border: none;
  background: transparent;
  color: var(--text-tertiary);
  cursor: pointer;
  border-radius: 4px;
  font-size: 12px;
  font-weight: 500;
  font-family: var(--font-sans);
  transition: all var(--transition-fast);
}

.auth-tab:hover {
  color: var(--text-secondary);
}

.auth-tab.active {
  background: var(--bg-elevated);
  color: var(--text-primary);
  box-shadow: var(--shadow-sm);
}

.input-with-btn {
  display: flex;
  gap: 6px;
}

.input-with-btn input {
  flex: 1;
  height: 32px;
  padding: 0 10px;
  background: var(--bg-base);
  border: 1px solid var(--border-default);
  border-radius: var(--radius-sm);
  color: var(--text-primary);
  font-size: 13px;
  font-family: var(--font-mono);
  outline: none;
}

.input-with-btn input:focus {
  border-color: var(--accent-blue);
}

.browse-btn {
  height: 32px;
  padding: 0 12px;
  border: 1px solid var(--border-default);
  border-radius: var(--radius-sm);
  background: var(--bg-surface);
  color: var(--text-secondary);
  cursor: pointer;
  font-size: 12px;
  white-space: nowrap;
  transition: all var(--transition-fast);
}

.browse-btn:hover {
  background: var(--bg-hover);
  color: var(--text-primary);
}

.form-info {
  display: flex;
  align-items: center;
  gap: 8px;
  padding: 10px 12px;
  background: rgba(88, 166, 255, 0.06);
  border: 1px solid rgba(88, 166, 255, 0.15);
  border-radius: var(--radius-sm);
  color: var(--text-secondary);
  font-size: 12px;
  line-height: 1.4;
}

.form-info svg {
  flex-shrink: 0;
  color: var(--accent-blue);
}

.form-error {
  display: flex;
  align-items: center;
  gap: 6px;
  padding: 8px 12px;
  background: rgba(248, 81, 73, 0.08);
  border: 1px solid rgba(248, 81, 73, 0.2);
  border-radius: var(--radius-sm);
  color: var(--accent-red);
  font-size: 12px;
}

.modal-footer {
  height: 52px;
  display: flex;
  align-items: center;
  justify-content: flex-end;
  gap: 8px;
  padding: 0 16px;
  border-top: 1px solid var(--border-subtle);
  flex-shrink: 0;
}

.btn-cancel {
  height: 30px;
  padding: 0 14px;
  border: 1px solid var(--border-default);
  border-radius: var(--radius-sm);
  background: transparent;
  color: var(--text-secondary);
  cursor: pointer;
  font-size: 12px;
  font-family: var(--font-sans);
  transition: all var(--transition-fast);
}

.btn-cancel:hover {
  background: var(--bg-hover);
  color: var(--text-primary);
}

.btn-save {
  height: 30px;
  padding: 0 16px;
  border: none;
  border-radius: var(--radius-sm);
  background: var(--accent-blue);
  color: #fff;
  cursor: pointer;
  font-size: 12px;
  font-weight: 600;
  font-family: var(--font-sans);
  transition: all var(--transition-fast);
}

.btn-save:hover:not(:disabled) {
  filter: brightness(1.1);
}

.btn-save:disabled {
  opacity: 0.5;
  cursor: not-allowed;
}
</style>

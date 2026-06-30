<template>
  <Teleport to="body">
    <Transition name="modal">
      <div v-if="visible" class="install-overlay" @click.self="close">
        <div class="install-dialog" role="dialog" aria-modal="true" aria-label="安装技能包">
          <!-- 头部 -->
          <div class="dialog-header">
            <h3>安装技能包</h3>
            <button class="dialog-close" aria-label="关闭" @click="close">&times;</button>
          </div>

          <!-- 主体 -->
          <div class="dialog-body">
            <!-- 来源切换 -->
            <div class="source-tabs">
              <button
                class="source-btn"
                :class="{ active: source === 'zip' }"
                @click="source = 'zip'"
              >
                <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" width="18" height="18">
                  <path d="M21 8v13H3V8" /><path d="M1 3h22v5H1z" /><path d="M10 12h4" />
                </svg>
                <span>ZIP 压缩包</span>
              </button>
              <button
                class="source-btn"
                :class="{ active: source === 'folder' }"
                @click="source = 'folder'"
              >
                <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" width="18" height="18">
                  <path d="M22 19a2 2 0 0 1-2 2H4a2 2 0 0 1-2-2V5a2 2 0 0 1 2-2h5l2 3h9a2 2 0 0 1 2 2z" />
                </svg>
                <span>文件夹</span>
              </button>
            </div>

            <!-- ZIP 拖拽区 -->
            <div
              v-if="source === 'zip'"
              class="drop-zone"
              :class="{ drag: isDragging, hasFile: selectedFile }"
              @click="triggerFileInput"
              @dragover.prevent="isDragging = true"
              @dragenter.prevent="isDragging = true"
              @dragleave.prevent="isDragging = false"
              @drop.prevent="onDrop"
            >
              <input
                ref="fileInputRef"
                type="file"
                accept=".zip"
                style="display: none"
                @change="onFilePick"
              />
              <template v-if="!selectedFile">
                <svg class="upload-icon" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" width="40" height="40">
                  <path d="M12 19V5" /><path d="M5 12l7-7 7 7" />
                </svg>
                <p class="drop-text">
                  拖拽 ZIP 到此处，或
                  <span class="drop-link">点击选择</span>
                </p>
                <p class="drop-hint">.zip 格式，最大 10MB</p>
              </template>
              <template v-else>
                <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" width="36" height="36">
                  <path d="M14 2H6a2 2 0 0 0-2 2v16a2 2 0 0 0 2 2h12a2 2 0 0 0 2-2V8z" />
                  <polyline points="14 2 14 8 20 8" />
                </svg>
                <p class="drop-text file-name">{{ selectedFile.name }}</p>
                <p class="drop-hint">{{ formatSize(selectedFile.size) }} · 点击重新选择</p>
              </template>
            </div>

            <!-- 文件夹选择区 -->
            <div v-else class="drop-zone folder-zone" @click="selectFolder">
              <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" width="40" height="40">
                <path d="M22 19a2 2 0 0 1-2 2H4a2 2 0 0 1-2-2V5a2 2 0 0 1 2-2h5l2 3h9a2 2 0 0 1 2 2z" />
              </svg>
              <p class="drop-text">
                <span class="drop-link">点击选择文件夹</span>
              </p>
              <p class="drop-hint">文件夹需包含 SKILL.md 文件</p>
              <p v-if="selectedFolder" class="drop-text file-name">{{ selectedFolder }}</p>
            </div>

            <!-- 错误提示 -->
            <p v-if="errorMsg" class="error-msg">{{ errorMsg }}</p>

            <!-- 高级选项 -->
            <label class="advanced-row">
              <input type="checkbox" v-model="forceOverwrite" />
              <span>强制覆盖已有版本</span>
            </label>

            <!-- SKILL.md 示例 -->
            <div class="example-section">
              <div class="example-title">SKILL.md 示例</div>
              <pre class="example-code">{{ SKILL_MD_EXAMPLE }}</pre>
            </div>
          </div>

          <!-- 底部操作 -->
          <div class="dialog-footer">
            <button class="btn-secondary" @click="close">取消</button>
            <button
              class="btn-primary"
              :disabled="installing || (source === 'zip' && !selectedFile)"
              @click="install"
            >
              <span v-if="installing">安装中...</span>
              <span v-else>安装</span>
            </button>
          </div>
        </div>
      </div>
    </Transition>
  </Teleport>
</template>

<script setup lang="ts">
import { ref, watch } from 'vue'
import { useSkillStore } from '@/stores/skills'
import { useToastStore } from '@/stores/toast'

const props = defineProps<{ visible: boolean }>()
const emit = defineEmits<{
  close: []
  installed: [skillId: string, overwritten: boolean]
}>()

const skillStore = useSkillStore()
const toast = useToastStore()

const source = ref<'zip' | 'folder'>('zip')
const isDragging = ref(false)
const selectedFile = ref<File | null>(null)
const selectedFolder = ref<string | null>(null)
const forceOverwrite = ref(false)
const errorMsg = ref('')
const installing = ref(false)
const fileInputRef = ref<HTMLInputElement | null>(null)

const SKILL_MD_EXAMPLE = `---
name: my-skill
slug: my-skill
version: 1.0.0
description: "技能描述"
category: coding
metadata: {"emoji": "⚡"}
---
## 使用场景
当用户需要 ... 时使用此技能`

// 打开时重置状态
watch(() => props.visible, (v) => {
  if (v) {
    source.value = 'zip'
    selectedFile.value = null
    selectedFolder.value = null
    forceOverwrite.value = false
    errorMsg.value = ''
    installing.value = false
    isDragging.value = false
  }
})

function close() {
  if (installing.value) return
  emit('close')
}

function triggerFileInput() {
  fileInputRef.value?.click()
}

function onFilePick(e: Event) {
  const target = e.target as HTMLInputElement
  const file = target.files?.[0]
  if (file) {
    selectedFile.value = file
    errorMsg.value = ''
  }
  target.value = '' // 允许重复选择同一文件
}

function onDrop(e: DragEvent) {
  isDragging.value = false
  const file = e.dataTransfer?.files?.[0]
  if (file) {
    if (!file.name.toLowerCase().endsWith('.zip')) {
      errorMsg.value = '请选择 .zip 格式的文件'
      return
    }
    selectedFile.value = file
    errorMsg.value = ''
  }
}

async function selectFolder() {
  errorMsg.value = ''
  const api = (window as Window).electronAPI
  if (!api?.fsSelectFolder) {
    errorMsg.value = '当前环境不支持文件夹选择（需 Electron 环境）'
    return
  }
  const folder = await api.fsSelectFolder()
  if (folder) {
    selectedFolder.value = folder
  }
}

async function install() {
  errorMsg.value = ''
  installing.value = true
  try {
    let result
    if (source.value === 'zip') {
      if (!selectedFile.value) {
        errorMsg.value = '请先选择 ZIP 文件'
        installing.value = false
        return
      }
      result = await skillStore.installFromZip(selectedFile.value, forceOverwrite.value)
    } else {
      result = await skillStore.installFromFolder(forceOverwrite.value)
    }

    if (result.success && result.skillId) {
      toast.success(result.overwritten ? '技能已更新（覆盖旧版本）' : '技能安装成功')
      emit('installed', result.skillId, !!result.overwritten)
      emit('close')
    } else {
      errorMsg.value = result.error || '安装失败'
      toast.error(result.error || '安装失败')
    }
  } finally {
    installing.value = false
  }
}

function formatSize(bytes: number): string {
  if (bytes < 1024) return `${bytes} B`
  if (bytes < 1024 * 1024) return `${(bytes / 1024).toFixed(1)} KB`
  return `${(bytes / 1024 / 1024).toFixed(2)} MB`
}
</script>

<style scoped>
.install-overlay {
  position: fixed;
  inset: 0;
  background: rgba(0, 0, 0, 0.6);
  backdrop-filter: blur(4px);
  display: flex;
  align-items: center;
  justify-content: center;
  z-index: 1000;
}

.install-dialog {
  width: 560px;
  max-height: 85vh;
  border: 1px solid var(--border-default);
  border-radius: 12px;
  display: flex;
  flex-direction: column;
  overflow: hidden;
  box-shadow: 0 16px 48px rgba(0, 0, 0, 0.5);
}

.dialog-header {
  display: flex;
  align-items: center;
  justify-content: space-between;
  padding: 16px 20px;
  border-bottom: 1px solid var(--divider-secondary);
}

.dialog-header h3 {
  margin: 0;
  font-size: 16px;
  font-weight: 600;
  color: #fff;
}

.dialog-close {
  background: none;
  border: none;
  color: #808080;
  font-size: 22px;
  cursor: pointer;
  padding: 0 4px;
  line-height: 1;
}

.dialog-close:hover { color: #fff; }

.dialog-body {
  padding: 20px;
  overflow-y: auto;
  flex: 1;
}

/* 来源切换 */
.source-tabs {
  display: flex;
  gap: 12px;
  margin-bottom: 16px;
}

.source-btn {
  flex: 1;
  display: flex;
  align-items: center;
  justify-content: center;
  gap: 8px;
  padding: 10px;
  background: transparent;
  border: 1px solid var(--border-default);
  border-radius: 8px;
  color: #a0a0a0;
  font-size: 13px;
  cursor: pointer;
  font-family: var(--font-sans);
  transition: all 0.15s;
}

.source-btn:hover { border-color: #5d5d5d; color: #e0e0e0; }
.source-btn.active {
  border-color: #7C3AED;
  background: rgba(124, 58, 237, 0.08);
  color: #fff;
}

/* 拖拽区 */
.drop-zone {
  border: 2px dashed #7C3AED;
  border-radius: 8px;
  padding: 32px 20px;
  text-align: center;
  cursor: pointer;
  transition: all 0.15s;
  background: rgba(124, 58, 237, 0.04);
}

.drop-zone:hover { background: rgba(124, 58, 237, 0.08); }
.drop-zone.drag {
  background: rgba(124, 58, 237, 0.15);
  border-color: #7C3AED;
}
.drop-zone.hasFile { border-style: solid; }

.folder-zone { border-color: #5d5d5d; background: transparent; }
.folder-zone:hover { background: rgba(255, 255, 255, 0.03); }

.upload-icon {
  color: #7C3AED;
  margin-bottom: 12px;
}

.drop-text {
  margin: 0 0 4px 0;
  font-size: 13px;
  color: #c0c0c0;
}

.drop-text.file-name {
  color: #fff;
  font-weight: 500;
  margin-top: 8px;
  word-break: break-all;
}

.drop-link {
  color: #3B82F6;
  cursor: pointer;
}

.drop-hint {
  margin: 0;
  font-size: 12px;
  color: #808080;
}

.error-msg {
  margin: 12px 0 0 0;
  padding: 8px 12px;
  background: rgba(248, 81, 73, 0.1);
  border: 1px solid rgba(248, 81, 73, 0.3);
  border-radius: 6px;
  color: #f85149;
  font-size: 12px;
}

/* 高级选项 */
.advanced-row {
  display: flex;
  align-items: center;
  gap: 8px;
  margin-top: 16px;
  font-size: 13px;
  color: #c0c0c0;
  cursor: pointer;
}

.advanced-row input[type="checkbox"] {
  accent-color: #7C3AED;
  cursor: pointer;
}

/* SKILL.md 示例 */
.example-section {
  margin-top: 16px;
}

.example-title {
  font-size: 12px;
  color: #808080;
  margin-bottom: 6px;
  font-weight: 500;
}

.example-code {
  margin: 0;
  padding: 12px;
  border: 1px solid var(--divider-secondary);
  border-radius: 6px;
  color: #c0c0c0;
  font-size: 12px;
  line-height: 1.6;
  font-family: 'Consolas', 'Monaco', monospace;
  white-space: pre;
  overflow-x: auto;
}

/* 底部 */
.dialog-footer {
  display: flex;
  justify-content: flex-end;
  gap: 8px;
  padding: 16px 20px;
  border-top: 1px solid var(--divider-secondary);
}

.btn-secondary {
  padding: 7px 16px;
  background: transparent;
  color: #c0c0c0;
  border: 1px solid var(--border-default);
  border-radius: 6px;
  font-size: 13px;
  cursor: pointer;
  font-family: var(--font-sans);
  transition: all 0.15s;
}

.btn-secondary:hover { background: var(--bg-hover); color: #fff; }

.btn-primary {
  padding: 7px 16px;
  background: #3B82F6;
  color: #fff;
  border: none;
  border-radius: 6px;
  font-size: 13px;
  cursor: pointer;
  font-family: var(--font-sans);
  font-weight: 500;
  transition: all 0.15s;
}

.btn-primary:hover { background: #2563EB; }
.btn-primary:disabled { opacity: 0.5; cursor: not-allowed; }

/* 过渡 */
.modal-enter-active, .modal-leave-active { transition: opacity 0.2s ease; }
.modal-enter-from, .modal-leave-to { opacity: 0; }
.modal-enter-active .install-dialog, .modal-leave-active .install-dialog { transition: transform 0.2s ease; }
.modal-enter-from .install-dialog, .modal-leave-to .install-dialog { transform: scale(0.95); }
</style>

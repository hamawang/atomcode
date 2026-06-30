<template>
  <Teleport to="body">
    <div v-if="visible" class="diff-overlay" @click.self="handleCancel">
      <div class="diff-modal">
        <div class="diff-header">
          <span class="diff-title">应用代码修改</span>
          <div class="diff-header-actions">
            <span v-if="blocks.length > 1" class="block-selector">
              <label>代码块:</label>
              <select v-model="activeBlockIdx">
                <option v-for="(_, i) in blocks" :key="i" :value="i">
                  {{ blocks[i].language }} ({{ i + 1 }}/{{ blocks.length }})
                </option>
              </select>
            </span>
            <button class="icon-btn" @click="handleCancel" title="关闭">
              <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2"><line x1="18" y1="6" x2="6" y2="18"/><line x1="6" y1="6" x2="18" y2="18"/></svg>
            </button>
          </div>
        </div>
        <div ref="diffContainer" class="diff-container"></div>
        <div class="diff-footer">
          <span class="diff-hint">左侧为原始代码，右侧为修改后代码</span>
          <div class="diff-actions">
            <button class="btn btn-cancel" @click="handleCancel">取消</button>
            <button class="btn btn-apply" @click="handleApply">应用修改</button>
          </div>
        </div>
      </div>
    </div>
  </Teleport>
</template>

<script setup lang="ts">
import { ref, watch, nextTick, onUnmounted } from 'vue'
import * as monaco from 'monaco-editor'

const props = defineProps<{
  visible: boolean
  originalContent: string
  blocks: Array<{ language: string; code: string }>
}>()

const emit = defineEmits<{
  apply: [code: string]
  cancel: []
}>()

const diffContainer = ref<HTMLElement | null>(null)
const activeBlockIdx = ref(0)
let diffEditor: monaco.editor.IStandaloneDiffEditor | null = null
let originalModel: monaco.editor.ITextModel | null = null
let modifiedModel: monaco.editor.ITextModel | null = null

watch(() => props.visible, async (visible) => {
  if (visible) {
    activeBlockIdx.value = 0
    await nextTick()
    initDiffEditor()
  } else {
    disposeDiffEditor()
  }
})

watch(() => activeBlockIdx.value, () => {
  updateModifiedModel()
})

function initDiffEditor() {
  if (!diffContainer.value) return
  disposeDiffEditor()

  const block = props.blocks[activeBlockIdx.value]
  const modifiedContent = block?.code || ''

  originalModel = monaco.editor.createModel(props.originalContent, 'plaintext')
  modifiedModel = monaco.editor.createModel(modifiedContent, block?.language || 'plaintext')

  diffEditor = monaco.editor.createDiffEditor(diffContainer.value, {
    theme: 'ckun-dark',
    readOnly: true,
    fontSize: 13,
    fontFamily: 'ui-monospace, "SF Mono", "Cascadia Mono", Menlo, Consolas, "Courier New", monospace',
    renderSideBySide: true,
    minimap: { enabled: false },
    scrollBeyondLastLine: false,
    automaticLayout: true,
  })

  diffEditor.setModel({
    original: originalModel,
    modified: modifiedModel,
  })
}

function updateModifiedModel() {
  if (!modifiedModel) return
  const block = props.blocks[activeBlockIdx.value]
  if (block) {
    modifiedModel.setValue(block.code)
    monaco.editor.setModelLanguage(modifiedModel, block.language || 'plaintext')
  }
}

function disposeDiffEditor() {
  diffEditor?.dispose()
  diffEditor = null
  originalModel?.dispose()
  originalModel = null
  modifiedModel?.dispose()
  modifiedModel = null
}

function handleApply() {
  const block = props.blocks[activeBlockIdx.value]
  if (block) {
    emit('apply', block.code)
  }
}

function handleCancel() {
  emit('cancel')
}

onUnmounted(() => {
  disposeDiffEditor()
})
</script>

<style scoped>
.diff-overlay {
  position: fixed;
  top: 0;
  left: 0;
  right: 0;
  bottom: 0;
  background: rgba(0, 0, 0, 0.6);
  display: flex;
  align-items: center;
  justify-content: center;
  z-index: 1000;
}

.diff-modal {
  width: 90vw;
  max-width: 1200px;
  height: 80vh;
  border: 1px solid #3a3a3a;
  border-radius: 8px;
  display: flex;
  flex-direction: column;
  overflow: hidden;
  box-shadow: 0 16px 48px rgba(0, 0, 0, 0.5);
}

.diff-header {
  height: 40px;
  display: flex;
  align-items: center;
  justify-content: space-between;
  padding: 0 16px;
  border-bottom: 1px solid var(--border-subtle);
  flex-shrink: 0;
}

.diff-title {
  font-size: 14px;
  font-weight: 600;
  color: var(--text-primary);
}

.diff-header-actions {
  display: flex;
  align-items: center;
  gap: 12px;
}

.block-selector {
  display: flex;
  align-items: center;
  gap: 6px;
  font-size: 12px;
  color: var(--text-secondary);
}

.block-selector label {
  font-family: var(--font-sans);
}

.block-selector select {
  height: 24px;
  border: 1px solid #3a3a3a;
  border-radius: 4px;
  color: var(--text-primary);
  font-size: 12px;
  padding: 0 6px;
  outline: none;
  font-family: var(--font-sans);
}

.icon-btn {
  width: 28px;
  height: 28px;
  display: flex;
  align-items: center;
  justify-content: center;
  border: none;
  background: transparent;
  color: var(--text-secondary);
  cursor: pointer;
  border-radius: 4px;
  transition: all 0.15s;
}

.icon-btn:hover {
  background: var(--bg-hover);
  color: var(--text-primary);
}

.icon-btn svg {
  width: 16px;
  height: 16px;
}

.diff-container {
  flex: 1;
  min-height: 0;
}

.diff-footer {
  height: 44px;
  display: flex;
  align-items: center;
  justify-content: space-between;
  padding: 0 16px;
  border-top: 1px solid var(--border-subtle);
  flex-shrink: 0;
}

.diff-hint {
  font-size: 12px;
  color: var(--text-tertiary);
  font-family: var(--font-sans);
}

.diff-actions {
  display: flex;
  gap: 8px;
}

.btn {
  height: 30px;
  padding: 0 16px;
  border: none;
  border-radius: 4px;
  font-size: 13px;
  font-family: var(--font-sans);
  cursor: pointer;
  transition: all 0.15s;
}

.btn-cancel {
  background: transparent;
  border: 1px solid #3a3a3a;
  color: var(--text-secondary);
}

.btn-cancel:hover {
  background: var(--bg-hover);
  color: var(--text-primary);
}

.btn-apply {
  background: var(--accent-blue);
  color: #fff;
}

.btn-apply:hover {
  background: #1a8ad8;
}
</style>

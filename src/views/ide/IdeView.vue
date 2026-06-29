<template>
  <div class="ide-view">
    <!-- 文件树面板 -->
    <div class="ide-sidebar">
      <FileExplorer ref="fileExplorerRef" @file-select="handleFileSelect" />
    </div>

    <!-- 编辑器区域 -->
    <div class="ide-editor">
      <CodeEditor ref="codeEditorRef" />
    </div>

    <!-- AI 聊天面板 -->
    <AiChatPanel v-if="showAiPanel" @close="showAiPanel = false" />

    <!-- Diff 预览弹窗 -->
    <DiffPreview
      :visible="showDiff"
      :original-content="diffOriginal"
      :blocks="diffBlocks"
      @apply="handleApplyCode"
      @cancel="showDiff = false"
    />

    <!-- AI 面板切换按钮 -->
    <button
      class="ai-toggle-btn"
      :class="{ active: showAiPanel }"
      @click="showAiPanel = !showAiPanel"
      :title="showAiPanel ? '关闭 AI 面板 (Ctrl+Shift+A)' : '打开 AI 面板 (Ctrl+Shift+A)'"
    >
      AI
    </button>
  </div>
</template>

<script setup lang="ts">
import { ref, nextTick, onMounted, onUnmounted } from 'vue'
import FileExplorer from '@/components/ide/FileExplorer.vue'
import CodeEditor from '@/components/ide/CodeEditor.vue'
import AiChatPanel from '@/components/ide/AiChatPanel.vue'
import DiffPreview from '@/components/ide/DiffPreview.vue'
import { useIdeStore } from '@/stores/ide'

const ideStore = useIdeStore()

const fileExplorerRef = ref<InstanceType<typeof FileExplorer> | null>(null)
const codeEditorRef = ref<InstanceType<typeof CodeEditor> | null>(null)

// ── AI 面板状态 ──
const showAiPanel = ref(false)

// ── Diff 预览状态 ──
const showDiff = ref(false)
const diffOriginal = ref('')
const diffBlocks = ref<Array<{ language: string; code: string }>>([])

// ── 事件处理函数 ──

function handleFileSelect(path: string, name: string) {
  codeEditorRef.value?.openFile(path, name)
}

function handleAiAction(e: Event) {
  const { prompt, selection } = (e as CustomEvent).detail
  if (prompt && selection) {
    showAiPanel.value = true
    ideStore.sendQuickAction(prompt, selection)
  }
}

function handleApplyCodeRequest(e: Event) {
  const { blocks } = (e as CustomEvent).detail
  if (!blocks || blocks.length === 0) return

  // 获取当前文件内容作为 diff 原始内容
  const file = codeEditorRef.value?.getActiveFile()
  diffOriginal.value = file?.content || ''
  diffBlocks.value = blocks
  showDiff.value = true
}

function handleApplyCode(code: string) {
  codeEditorRef.value?.applyCodeChange(code)
  showDiff.value = false
}

function handleAddFileContext(e: Event) {
  const { filePath, fileName, language, content, isDirectory } = (e as CustomEvent).detail
  if (!content) return

  // 打开 AI 面板
  showAiPanel.value = true

  // 将文件添加为输入框的上下文标签（不立即发送）
  window.dispatchEvent(new CustomEvent('ide:add-pending-context', {
    detail: {
      filePath,
      fileName,
      language: language || '',
      content,
      isDirectory: isDirectory || false,
    },
  }))
}

function handleKeydown(e: KeyboardEvent) {
  if ((e.ctrlKey || e.metaKey) && e.shiftKey && e.key === 'A') {
    e.preventDefault()
    showAiPanel.value = !showAiPanel.value
  }
}

// ── 生命周期 ──

onMounted(async () => {
  // 等待 nextTick 确保 CodeEditor ref 已就绪（Monaco 异步初始化）
  await nextTick()
  if (codeEditorRef.value) {
    ideStore.setCodeEditor(codeEditorRef.value)
  }

  // 监听自定义事件
  window.addEventListener('ide:ai-action', handleAiAction)
  window.addEventListener('ide:apply-code', handleApplyCodeRequest)
  window.addEventListener('ide:add-file-context', handleAddFileContext)
  window.addEventListener('keydown', handleKeydown)
})

onUnmounted(() => {
  window.removeEventListener('ide:ai-action', handleAiAction)
  window.removeEventListener('ide:apply-code', handleApplyCodeRequest)
  window.removeEventListener('ide:add-file-context', handleAddFileContext)
  window.removeEventListener('keydown', handleKeydown)
})
</script>

<style scoped>
.ide-view {
  display: flex;
  flex: 1;
  overflow: hidden;
  background: #111111;
  position: relative;
}

.ide-sidebar {
  width: 240px;
  background: #000000;
  border-right: 1px solid #1a1a1a;
  display: flex;
  flex-direction: column;
  flex-shrink: 0;
  overflow: hidden;
}

.ide-editor {
  flex: 1;
  display: flex;
  overflow: hidden;
  background: #1e1e1e;
}

/* AI 面板切换按钮 */
.ai-toggle-btn {
  position: absolute;
  right: 0;
  top: 50%;
  transform: translateY(-50%);
  width: 24px;
  height: 48px;
  display: flex;
  align-items: center;
  justify-content: center;
  background: #2a2a2a;
  border: 1px solid #3a3a3a;
  border-right: none;
  border-radius: 6px 0 0 6px;
  color: #888888;
  font-size: 10px;
  font-weight: 700;
  letter-spacing: 0.5px;
  cursor: pointer;
  transition: all 0.15s ease;
  z-index: 10;
}

.ai-toggle-btn:hover {
  background: #3a3a3a;
  color: #ffffff;
  width: 28px;
}

.ai-toggle-btn.active {
  background: var(--accent-blue, #0078d4);
  color: #ffffff;
  border-color: var(--accent-blue, #0078d4);
}
</style>

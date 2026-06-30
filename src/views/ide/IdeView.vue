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
    <AiChatPanel v-if="ideStore.showAiPanel" @close="ideStore.showAiPanel = false" />

    <!-- Diff 预览弹窗 -->
    <DiffPreview
      :visible="showDiff"
      :original-content="diffOriginal"
      :blocks="diffBlocks"
      @apply="handleApplyCode"
      @cancel="showDiff = false"
    />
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
    ideStore.showAiPanel = true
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
  ideStore.showAiPanel = true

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
    ideStore.toggleAiPanel()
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
  position: relative;
}

.ide-sidebar {
  width: 240px;
  border-right: 1px solid var(--divider-primary);
  display: flex;
  flex-direction: column;
  flex-shrink: 0;
  overflow: hidden;
}

.ide-editor {
  flex: 1;
  display: flex;
  overflow: hidden;
}
</style>

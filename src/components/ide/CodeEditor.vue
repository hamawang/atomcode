<template>
  <div class="code-editor">
    <div class="editor-tabs" v-if="tabs.length > 0">
      <div
        v-for="tab in tabs"
        :key="tab.path"
        class="editor-tab"
        :class="{ active: tab.path === activeTab }"
        @click="switchTab(tab.path)"
        @contextmenu.prevent="showTabContextMenu($event, tab)"
      >
        <span class="tab-name">{{ tab.name }}</span>
        <span v-if="tab.dirty" class="tab-modified">●</span>
        <button class="tab-close" @click.stop="closeTab(tab.path)">
          <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2"><line x1="18" y1="6" x2="6" y2="18"/><line x1="6" y1="6" x2="18" y2="18"/></svg>
        </button>
      </div>
    </div>

    <!-- 标签右键菜单 -->
    <div
      v-if="tabContextMenu.visible"
      class="tab-context-menu"
      :style="{ left: tabContextMenu.x + 'px', top: tabContextMenu.y + 'px' }"
      @click.stop
    >
      <div class="context-menu-item" @click="handleTabAction('add-to-ai')">
        <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" width="14" height="14"><path d="M21 15a2 2 0 0 1-2 2H7l-4 4V5a2 2 0 0 1 2-2h14a2 2 0 0 1 2 2z"/></svg>
        加入 AI 对话
      </div>
      <div class="context-menu-item" @click="handleTabAction('copy-path')">
        <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" width="14" height="14"><rect x="9" y="9" width="13" height="13" rx="2" ry="2"/><path d="M5 15H4a2 2 0 0 1-2-2V4a2 2 0 0 1 2-2h9a2 2 0 0 1 2 2v1"/></svg>
        复制路径
      </div>
      <div class="context-menu-separator"></div>
      <div class="context-menu-item" @click="handleTabAction('close-right')">
        关闭右边
      </div>
      <div class="context-menu-item" @click="handleTabAction('close-left')">
        关闭左边
      </div>
      <div class="context-menu-item" @click="handleTabAction('close-current')">
        关闭当前
      </div>
      <div class="context-menu-item" @click="handleTabAction('close-all')">
        关闭全部
      </div>
    </div>

    <div class="editor-wrapper">
      <div ref="editorContainer" class="editor-container" v-show="tabs.length > 0"></div>
      <div v-if="tabs.length === 0" class="editor-empty">

      </div>
    </div>
  </div>
</template>

<script setup lang="ts">
import { ref, markRaw, onMounted, onUnmounted, nextTick } from 'vue'
import * as monaco from 'monaco-editor'

interface EditorTab {
  path: string
  name: string
  language: string
  content: string
  model: monaco.editor.ITextModel
  dirty: boolean
}

// markRaw 包装 model，避免 Vue 响应式系统处理 Monaco 模型（影响性能）
function createTab(path: string, name: string, language: string, content: string, model: monaco.editor.ITextModel): EditorTab {
  return { path, name, language, content, model: markRaw(model), dirty: false }
}

const editorContainer = ref<HTMLElement | null>(null)
const tabs = ref<EditorTab[]>([])
const activeTab = ref('')
let editor: monaco.editor.IStandaloneCodeEditor | null = null
let isEditorReady = false

// ── 标签右键菜单状态 ──
const tabContextMenu = ref({
  visible: false,
  x: 0,
  y: 0,
  targetTab: null as EditorTab | null,
})

const extToLang: Record<string, string> = {
  ts: 'typescript', tsx: 'typescript', js: 'javascript', jsx: 'javascript',
  vue: 'html', py: 'python', json: 'json', md: 'markdown',
  css: 'css', scss: 'scss', less: 'less', html: 'html', htm: 'html',
  xml: 'xml', yaml: 'yaml', yml: 'yaml', toml: 'ini',
  sh: 'shell', bash: 'shell', zsh: 'shell', bat: 'bat', cmd: 'bat',
  sql: 'sql', graphql: 'graphql', dockerfile: 'dockerfile',
  txt: 'plaintext', log: 'plaintext',
}

function getLanguage(fileName: string): string {
  const lower = fileName.toLowerCase()
  if (lower === 'dockerfile') return 'dockerfile'
  const ext = lower.split('.').pop() || ''
  return extToLang[ext] || 'plaintext'
}

function waitForEditor(): Promise<void> {
  return new Promise((resolve) => {
    if (isEditorReady && editor) {
      resolve()
      return
    }
    const check = () => {
      if (isEditorReady && editor) {
        resolve()
      } else {
        requestAnimationFrame(check)
      }
    }
    requestAnimationFrame(check)
  })
}

async function openFile(path: string, name: string) {
  await waitForEditor()
  await nextTick()

  const existing = tabs.value.find((t) => t.path === path)
  if (existing) {
    switchTab(path)
    return
  }

  const api = window.electronAPI
  if (!api) return

  try {
    const content = await api.fsReadFile(path)
    const language = getLanguage(name)
    const uri = monaco.Uri.file(path)
    const model = monaco.editor.createModel(content, language, uri)

    const tab: EditorTab = createTab(path, name, language, content, model)
    tabs.value.push(tab)

    model.onDidChangeContent(() => {
      tab.dirty = model.getValue() !== tab.content
    })

    switchTab(path)
  } catch (err) {
    console.error('Failed to open file:', err)
  }
}

function switchTab(path: string) {
  activeTab.value = path
  const tab = tabs.value.find((t) => t.path === path)
  if (tab && editor) {
    editor.setModel(tab.model)
    editor.layout()
    editor.focus()
  }
}

function closeTab(path: string) {
  const idx = tabs.value.findIndex((t) => t.path === path)
  if (idx === -1) return

  const tab = tabs.value[idx]
  tab.model.dispose()
  tabs.value.splice(idx, 1)

  if (activeTab.value === path) {
    if (tabs.value.length > 0) {
      const newIdx = Math.min(idx, tabs.value.length - 1)
      switchTab(tabs.value[newIdx].path)
    } else {
      activeTab.value = ''
    }
  }
}

// ── 标签右键菜单 ──

function showTabContextMenu(e: MouseEvent, tab: EditorTab) {
  tabContextMenu.value = {
    visible: true,
    x: e.clientX,
    y: e.clientY,
    targetTab: tab,
  }
}

function hideTabContextMenu() {
  tabContextMenu.value.visible = false
  tabContextMenu.value.targetTab = null
}

function handleTabAction(action: string) {
  const target = tabContextMenu.value.targetTab
  if (!target) return

  switch (action) {
    case 'add-to-ai': {
      // 将文件内容作为上下文发送到 AI
      window.dispatchEvent(new CustomEvent('ide:add-file-context', {
        detail: {
          filePath: target.path,
          fileName: target.name,
          language: target.language,
          content: target.model.getValue(),
        },
      }))
      break
    }
    case 'copy-path': {
      navigator.clipboard.writeText(target.path).catch(() => {})
      break
    }
    case 'close-right': {
      const idx = tabs.value.findIndex((t) => t.path === target.path)
      if (idx === -1) break
      const toClose = tabs.value.slice(idx + 1)
      for (const t of toClose) t.model.dispose()
      tabs.value.splice(idx + 1)
      // 仅当活动标签被关闭时才切换
      if (!tabs.value.find(t => t.path === activeTab.value)) {
        if (tabs.value.length > 0) {
          switchTab(tabs.value[Math.min(idx, tabs.value.length - 1)].path)
        } else {
          activeTab.value = ''
        }
      }
      break
    }
    case 'close-left': {
      const idx = tabs.value.findIndex((t) => t.path === target.path)
      if (idx === -1) break
      const toClose = tabs.value.slice(0, idx)
      for (const t of toClose) t.model.dispose()
      tabs.value.splice(0, idx)
      // 仅当活动标签被关闭时才切换
      if (!tabs.value.find(t => t.path === activeTab.value)) {
        if (tabs.value.length > 0) {
          switchTab(tabs.value[0].path)
        } else {
          activeTab.value = ''
        }
      }
      break
    }
    case 'close-current': {
      closeTab(target.path)
      break
    }
    case 'close-all': {
      for (const t of tabs.value) t.model.dispose()
      tabs.value = []
      activeTab.value = ''
      break
    }
  }

  hideTabContextMenu()
}

async function saveFile() {
  if (!activeTab.value) return
  const tab = tabs.value.find((t) => t.path === activeTab.value)
  if (!tab || !tab.dirty || !editor) return

  const api = window.electronAPI
  if (!api) return

  try {
    const content = tab.model.getValue()
    await api.fsWriteFile(tab.path, content)
    tab.content = content
    tab.dirty = false
  } catch (err) {
    console.error('Failed to save file:', err)
  }
}

// ── AI 功能 expose 方法 ──

function getActiveFile(): { path: string; name: string; language: string; content: string } | null {
  if (!activeTab.value) return null
  const tab = tabs.value.find((t) => t.path === activeTab.value)
  if (!tab) return null
  return {
    path: tab.path,
    name: tab.name,
    language: tab.language,
    content: tab.model.getValue(),
  }
}

function getSelection(): { content: string; startLine: number; endLine: number } | null {
  if (!editor) return null
  const selection = editor.getSelection()
  if (!selection || selection.isEmpty()) return null
  const content = editor.getModel()?.getValueInRange(selection) || ''
  if (!content.trim()) return null
  return {
    content,
    startLine: selection.startLineNumber,
    endLine: selection.endLineNumber,
  }
}

function applyCodeChange(newContent: string) {
  if (!activeTab.value || !editor) return
  const tab = tabs.value.find((t) => t.path === activeTab.value)
  if (!tab) return
  tab.model.setValue(newContent)
  // dirty 状态由 onDidChangeContent 监听器自动更新
}

// ── AI 右键菜单操作 ──

const aiActions = [
  { id: 'ai-explain', label: 'AI: 解释代码', prompt: '请详细解释以下代码的作用、逻辑和设计思路：' },
  { id: 'ai-refactor', label: 'AI: 重构代码', prompt: '请重构以下代码，提高可读性、性能和可维护性，并说明改动原因：' },
  { id: 'ai-comment', label: 'AI: 添加注释', prompt: '请为以下代码添加清晰的中文注释，解释关键逻辑：' },
  { id: 'ai-bug', label: 'AI: 查找 Bug', prompt: '请仔细检查以下代码，找出可能的 bug、边界问题或安全隐患：' },
  { id: 'ai-test', label: 'AI: 生成单元测试', prompt: '请为以下代码生成完整的单元测试，覆盖主要逻辑和边界情况：' },
]

function registerAiActions() {
  if (!editor) return
  for (const action of aiActions) {
    editor.addAction({
      id: action.id,
      label: action.label,
      contextMenuGroupId: 'ai-assistant',
      contextMenuOrder: 1,
      run: () => {
        const sel = getSelection()
        if (!sel) return
        // 通过自定义事件通知 AiChatPanel
        window.dispatchEvent(new CustomEvent('ide:ai-action', {
          detail: { prompt: action.prompt, selection: sel },
        }))
      },
    })
  }
}

function handleKeydown(e: KeyboardEvent) {
  if ((e.ctrlKey || e.metaKey) && e.key === 's') {
    e.preventDefault()
    saveFile()
  }
  if (e.key === 'Escape' && tabContextMenu.value.visible) {
    hideTabContextMenu()
  }
}

function handleClickOutside(e: MouseEvent) {
  if (tabContextMenu.value.visible) {
    hideTabContextMenu()
  }
}

let resizeObserver: ResizeObserver | null = null

onMounted(async () => {
  await nextTick()

  if (!editorContainer.value) return

  editor = monaco.editor.create(editorContainer.value, {
    theme: 'ckun-dark',
    fontSize: 13,
    fontFamily: 'ui-monospace, "SF Mono", "Cascadia Mono", Menlo, Consolas, "Courier New", monospace',
    fontLigatures: true,
    minimap: { enabled: true },
    lineNumbers: 'on',
    renderLineHighlight: 'all',
    scrollBeyondLastLine: false,
    automaticLayout: false,
    tabSize: 2,
    wordWrap: 'off',
    padding: { top: 6 },
  })

  isEditorReady = true

  registerAiActions()

  setTimeout(() => editor?.layout(), 50)
  setTimeout(() => editor?.layout(), 200)

  resizeObserver = new ResizeObserver(() => {
    editor?.layout()
  })
  resizeObserver.observe(editorContainer.value)

  window.addEventListener('keydown', handleKeydown)
  window.addEventListener('click', handleClickOutside)
})

onUnmounted(() => {
  resizeObserver?.disconnect()
  editor?.dispose()
  tabs.value.forEach((t) => t.model.dispose())
  window.removeEventListener('keydown', handleKeydown)
  window.removeEventListener('click', handleClickOutside)
})

defineExpose({ openFile, getActiveFile, getSelection, applyCodeChange })
</script>

<style scoped>
.code-editor {
  display: flex;
  flex-direction: column;
  flex: 1;
  min-width: 0;
  min-height: 0;
  overflow: hidden;
}

.editor-tabs {
  height: 32px;
  display: flex;
  align-items: flex-end;
  border-bottom: 1px solid var(--divider-primary);
  padding: 0 4px;
  gap: 1px;
  flex-shrink: 0;
  overflow-x: auto;
  overflow-y: hidden;
  scrollbar-width: none;
}

.editor-tabs::-webkit-scrollbar {
  display: none;
}

.editor-tab {
  height: 28px;
  padding: 0 10px;
  display: flex;
  align-items: center;
  gap: 6px;
  border: 1px solid transparent;
  border-bottom: none;
  border-radius: 4px 4px 0 0;
  background: transparent;
  color: #969696;
  cursor: pointer;
  font-size: 12px;
  font-family: var(--font-sans);
  white-space: nowrap;
  flex-shrink: 0;
  transition: all 0.1s;
}

.editor-tab:hover {
  color: #cccccc;
  background: var(--bg-hover);
}

.editor-tab.active {
  color: #ffffff;
  border-color: var(--divider-primary);
  margin-bottom: -1px;
  padding-bottom: 1px;
}

.tab-close {
  width: 16px;
  height: 16px;
  display: flex;
  align-items: center;
  justify-content: center;
  border: none;
  background: transparent;
  border-radius: 3px;
  color: #6e6e6e;
  cursor: pointer;
  opacity: 0;
  transition: opacity 0.1s;
}

.editor-tab:hover .tab-close,
.editor-tab.active .tab-close {
  opacity: 1;
}

.tab-close:hover {
  background: #094771;
  color: #f48771;
}

.tab-close svg {
  width: 10px;
  height: 10px;
}

.tab-modified {
  font-size: 10px;
  color: #cccccc;
  margin-left: -2px;
}

.editor-wrapper {
  flex: 1;
  position: relative;
  min-height: 0;
  min-width: 0;
}

.editor-container {
  position: absolute;
  top: 0;
  left: 0;
  right: 0;
  bottom: 0;
}

.editor-empty {
  position: absolute;
  top: 0;
  left: 0;
  right: 0;
  bottom: 0;
  display: flex;
  align-items: center;
  justify-content: center;
  pointer-events: none;
  z-index: 1;
}

.empty-text {
  font-size: 13px;
  color: #6e6e6e;
  font-family: var(--font-sans);
}

/* 标签右键菜单 */
.tab-context-menu {
  position: fixed;
  z-index: 1000;
  border: 1px solid #3a3a3a;
  border-radius: 6px;
  padding: 4px 0;
  min-width: 160px;
  box-shadow: 0 4px 12px rgba(0, 0, 0, 0.4);
  font-family: var(--font-sans);
}

.context-menu-item {
  display: flex;
  align-items: center;
  gap: 8px;
  padding: 6px 12px;
  font-size: 12px;
  color: #cccccc;
  cursor: pointer;
  transition: background 0.1s;
  white-space: nowrap;
}

.context-menu-item:hover {
  background: #094771;
  color: #ffffff;
}

.context-menu-item svg {
  flex-shrink: 0;
  opacity: 0.7;
}

.context-menu-separator {
  height: 1px;
  background: var(--bg-hover);
  margin: 4px 0;
}
</style>

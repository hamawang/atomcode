<template>
  <div class="ai-chat-panel" :style="{ width: panelWidth + 'px' }">
    <!-- 左侧拖拽手柄 -->
    <div class="resize-handle" @mousedown="startResize"></div>
    <!-- 顶部栏 -->
    <div class="panel-header">
      <div class="header-actions">
        <button class="icon-btn" title="历史记录" @click="showHistoryPanel = !showHistoryPanel">
          <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" width="14" height="14"><circle cx="12" cy="12" r="10"/><polyline points="12 6 12 12 16 14"/></svg>
        </button>
        <button class="icon-btn" title="新建对话" @click="handleNewChat">
          <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2"><line x1="12" y1="5" x2="12" y2="19"/><line x1="5" y1="12" x2="19" y2="12"/></svg>
        </button>
        <button class="icon-btn" title="关闭面板" @click="$emit('close')">
          <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2"><line x1="18" y1="6" x2="6" y2="18"/><line x1="6" y1="6" x2="18" y2="18"/></svg>
        </button>
      </div>
    </div>

    <!-- 主内容区 -->
    <div class="main-content" ref="messagesEl">
      <!-- 空状态 -->
      <div v-if="currentMessages.length === 0" class="empty-state">
        <div class="empty-icon-wrapper">
          <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.5" width="40" height="40">
            <rect x="2" y="4" width="20" height="16" rx="2"/>
            <path d="M6 8h.01M10 8h.01M14 8h.01"/>
            <path d="M6 12h12M6 16h8"/>
          </svg>
        </div>
        <h3 class="empty-title">与 Agent 协作</h3>
        <p class="empty-desc">端到端执行常规开发任务，支持使用配置的MCP</p>
      </div>

      <!-- 消息列表 -->
      <div v-else class="messages-list">
        <div
          v-for="msg in displayMessages"
          :key="msg.id"
          class="message-row"
          :class="msg.role"
        >
          <div class="message-avatar">
            <span v-if="msg.role === 'assistant'" class="avatar-ai">AI</span>
            <span v-else class="avatar-user">我</span>
          </div>
          <div class="message-body">
            <!-- 消息内容 -->
            <div class="markdown-body" v-html="renderMarkdown(msg.content || msg.streamingContent || '')"></div>
            <!-- 代码块操作按钮（AI 消息） -->
            <div v-if="msg.role === 'assistant' && msg.content" class="msg-actions">
              <button class="action-btn" @click="copyContent(msg.content)" title="复制">
                <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" width="12" height="12"><rect x="9" y="9" width="13" height="13" rx="2" ry="2"/><path d="M5 15H4a2 2 0 0 1-2-2V4a2 2 0 0 1 2-2h9a2 2 0 0 1 2 2v1"/></svg>
                复制
              </button>
              <button class="action-btn" @click="applyCode(msg.content)" title="应用代码" v-if="hasCodeBlock(msg.content)">
                <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" width="12" height="12"><polyline points="16 18 22 12 16 6"/><polyline points="8 6 2 12 8 18"/></svg>
                应用
              </button>
            </div>
          </div>
        </div>
        <!-- 加载中 -->
        <div v-if="store.streaming" class="message-row assistant">
          <div class="message-avatar"><span class="avatar-ai">AI</span></div>
          <div class="message-body"><div class="thinking-dots"><span></span><span></span><span></span></div></div>
        </div>
      </div>

      <!-- 历史面板（点击历史按钮弹出） -->
      <div v-if="showHistoryPanel" class="history-panel-overlay">
        <div class="history-panel">
          <div class="history-panel-header">
            <span class="history-panel-title">历史任务</span>
            <button class="icon-btn" @click="showHistoryPanel = false" title="关闭">
              <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2"><line x1="18" y1="6" x2="6" y2="18"/><line x1="6" y1="6" x2="18" y2="18"/></svg>
            </button>
          </div>
          <div class="history-panel-list">
            <div v-for="group in groupedConversations" :key="group.label" class="history-group">
              <div class="history-group-label">{{ group.label }}</div>
              <div
                v-for="conv in group.items"
                :key="conv.id"
                class="history-panel-item"
                :class="{ active: conv.id === store.currentConvId }"
                @click="handleSwitchConv(conv.id)"
              >
                <span class="history-panel-item-dot" :class="{ active: conv.id === store.currentConvId }"></span>
                <span class="history-panel-item-title">{{ conv.title }}</span>
                <button class="history-panel-item-delete" @click.stop="handleDeleteConv(conv.id)" title="删除">
                  <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" width="12" height="12"><polyline points="3 6 5 6 21 6"/><path d="M19 6v14a2 2 0 0 1-2 2H7a2 2 0 0 1-2-2V6m3 0V4a2 2 0 0 1 2-2h4a2 2 0 0 1 2 2v2"/></svg>
                </button>
              </div>
            </div>
            <div v-if="store.conversations.length === 0" class="history-panel-empty">
              暂无历史对话
            </div>
          </div>
        </div>
      </div>
    </div>

    <!-- 输入区域 -->
    <div class="input-section">
      <!-- 输入框容器 -->
      <div class="input-container">
        <!-- 上下文标签 -->
        <div v-if="pendingContexts.length > 0" class="pending-contexts">
          <span v-for="ctx in pendingContexts" :key="ctx.id" class="pending-tag">
            <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" width="10" height="10"><path d="M14.5 2H6a2 2 0 0 0-2 2v16a2 2 0 0 0 2 2h12a2 2 0 0 0 2-2V7.5L14.5 2z"/><polyline points="14 2 14 8 20 8"/></svg>
            {{ ctx.fileName }}
            <button class="tag-remove" @click="removePendingContext(ctx.id)">
              <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" width="8" height="8"><line x1="18" y1="6" x2="6" y2="18"/><line x1="6" y1="6" x2="18" y2="18"/></svg>
            </button>
          </span>
        </div>

        <textarea
          ref="inputRef"
          v-model="inputText"
          class="chat-input"
          rows="1"
          placeholder="输入消息..."
          :disabled="store.streaming"
          @keydown="handleKeydown"
          @input="autoResize"
        ></textarea>
      </div>

      <!-- 工具栏 -->
      <div class="input-toolbar">
        <div class="toolbar-left">
          <button class="tool-btn" title="@提及">
            <span class="tool-btn-text">@</span>
          </button>
          <button class="tool-btn" title="添加文件">
            <span class="tool-btn-text">#</span>
          </button>
          <button class="tool-btn" title="添加图片">
            <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" width="14" height="14"><rect x="3" y="3" width="18" height="18" rx="2" ry="2"/><circle cx="8.5" cy="8.5" r="1.5"/><polyline points="21 15 16 10 5 21"/></svg>
          </button>
        </div>

        <div class="toolbar-center">
          <!-- 模型选择器 -->
          <div class="model-selector" ref="modelSelectorRef">
            <button class="model-selector-btn" @click="showModelDropdown = !showModelDropdown">
              {{ currentModelName }}
              <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" width="10" height="10"><polyline points="6 9 12 15 18 9"/></svg>
            </button>
            <div v-if="showModelDropdown" class="model-dropdown">
              <div
                v-for="model in chatStore.models"
                :key="model.id"
                class="model-dropdown-item"
                :class="{ active: model.id === selectedModelId }"
                @click="selectModel(model.id)"
              >
                {{ model.name || model.id }}
              </div>
            </div>
          </div>
        </div>

        <div class="toolbar-right">
          <button class="tool-btn sparkle-btn" title="快捷操作">
            <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" width="14" height="14"><path d="M12 2l2.4 7.2L22 12l-7.6 2.8L12 22l-2.4-7.2L2 12l7.6-2.8z"/></svg>
          </button>
          <button
            v-if="!store.streaming"
            class="send-btn"
            :disabled="!inputText.trim() && pendingContexts.length === 0"
            @click="handleSend"
            title="发送"
          >
            <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2.5" width="16" height="16">
              <line x1="12" y1="19" x2="12" y2="5"/>
              <polyline points="5 12 12 5 19 12"/>
            </svg>
          </button>
          <button v-else class="abort-btn" @click="store.abortStream()" title="中止">
            <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2"><rect x="6" y="6" width="12" height="12" rx="2"/></svg>
          </button>
        </div>
      </div>
    </div>
  </div>
</template>

<script setup lang="ts">
import { ref, computed, watch, nextTick, onMounted, onUnmounted } from 'vue'
import { marked } from 'marked'
import hljs from 'highlight.js'
import { useIdeStore } from '@/stores/ide'
import { useChatStore } from '@/stores/chat'

marked.setOptions({
  highlight: (code, lang) => {
    try {
      return lang && hljs.getLanguage(lang)
        ? hljs.highlight(code, { language: lang }).value
        : hljs.highlightAuto(code).value
    } catch { return code }
  },
  breaks: true,
  gfm: true,
})

const store = useIdeStore()
const chatStore = useChatStore()

const messagesEl = ref<HTMLElement | null>(null)
const inputRef = ref<HTMLTextAreaElement | null>(null)
const inputText = ref('')
const showHistoryPanel = ref(false)

// ── 面板宽度拖拽 ──
const MIN_WIDTH = 280
const MAX_WIDTH = 700
const panelWidth = ref(380)

function startResize(e: MouseEvent) {
  e.preventDefault()
  const startX = e.clientX
  const startWidth = panelWidth.value

  function onMouseMove(ev: MouseEvent) {
    const delta = startX - ev.clientX
    const newWidth = Math.min(MAX_WIDTH, Math.max(MIN_WIDTH, startWidth + delta))
    panelWidth.value = newWidth
  }

  function onMouseUp() {
    document.removeEventListener('mousemove', onMouseMove)
    document.removeEventListener('mouseup', onMouseUp)
    document.body.style.cursor = ''
    document.body.style.userSelect = ''
  }

  document.addEventListener('mousemove', onMouseMove)
  document.addEventListener('mouseup', onMouseUp)
  document.body.style.cursor = 'col-resize'
  document.body.style.userSelect = 'none'
}

// ── 模型选择 ──
const selectedModelId = ref(chatStore.selectedModelId || 'instruct')
const showModelDropdown = ref(false)
const modelSelectorRef = ref<HTMLElement | null>(null)

const currentModelName = computed(() => {
  const model = chatStore.models.find(m => m.id === selectedModelId.value)
  return model?.name || model?.id || selectedModelId.value
})

function selectModel(id: string) {
  selectedModelId.value = id
  chatStore.selectedModelId = id
  showModelDropdown.value = false
}

function handleModelClickOutside(e: MouseEvent) {
  if (modelSelectorRef.value && !modelSelectorRef.value.contains(e.target as Node)) {
    showModelDropdown.value = false
  }
}

onMounted(() => {
  window.addEventListener('ide:add-pending-context', handleAddPendingContext as EventListener)
  document.addEventListener('click', handleModelClickOutside)
})

onUnmounted(() => {
  window.removeEventListener('ide:add-pending-context', handleAddPendingContext as EventListener)
  document.removeEventListener('click', handleModelClickOutside)
})

// ── 待发送上下文标签 ──
interface PendingContext {
  id: string
  filePath: string
  fileName: string
  language: string
  content: string
  isDirectory: boolean
}

const pendingContexts = ref<PendingContext[]>([])

function addPendingContext(ctx: Omit<PendingContext, 'id'>) {
  if (!pendingContexts.value.find(c => c.filePath === ctx.filePath)) {
    pendingContexts.value.push({
      ...ctx,
      id: Math.random().toString(36).slice(2, 10),
    })
  }
}

function removePendingContext(id: string) {
  pendingContexts.value = pendingContexts.value.filter(c => c.id !== id)
}

// ── 对话分组（用于历史面板） ──
interface ConvGroup {
  label: string
  items: Array<{ id: string; title: string; updated_at: string }>
}

const groupedConversations = computed<ConvGroup[]>(() => {
  const groups: ConvGroup[] = []
  const now = new Date()
  const today = new Date(now.getFullYear(), now.getMonth(), now.getDate())
  const yesterday = new Date(today.getTime() - 86400000)

  for (const conv of store.conversations) {
    const d = new Date(conv.updated_at)
    let label: string
    if (d >= today) label = '今天'
    else if (d >= yesterday) label = '昨天'
    else label = d.toLocaleDateString('zh-CN', { month: 'long', day: 'numeric' })

    const group = groups.find(g => g.label === label)
    if (group) group.items.push(conv)
    else groups.push({ label, items: [conv] })
  }
  return groups
})

// ── 消息计算 ──
const currentMessages = computed(() => store.messages)
const displayMessages = computed(() =>
  currentMessages.value.map(m => ({
    ...m,
    content: m.content || m.streamingContent || '',
  }))
)

// ── 监听 ──
watch(() => currentMessages.value.length, async () => {
  await nextTick()
  scrollToBottom()
})

watch(
  () => currentMessages.value.map(m => m.streamingContent).join(''),
  () => {
    if (store.streaming) scrollToBottom()
  }
)

watch(() => chatStore.selectedModelId, (id) => {
  if (id) selectedModelId.value = id
})

function handleAddPendingContext(e: Event) {
  const detail = (e as CustomEvent).detail
  addPendingContext(detail)
  nextTick(() => inputRef.value?.focus())
}

// ── 方法 ─
function scrollToBottom() {
  if (messagesEl.value) {
    messagesEl.value.scrollTop = messagesEl.value.scrollHeight
  }
}

function renderMarkdown(text: string): string {
  try {
    return marked.parse(text) as string
  } catch {
    return text
  }
}

function handleKeydown(e: KeyboardEvent) {
  if (e.key === 'Enter' && !e.shiftKey) {
    e.preventDefault()
    handleSend()
  }
}

function autoResize() {
  const el = inputRef.value
  if (el) {
    el.style.height = 'auto'
    el.style.height = Math.min(el.scrollHeight, 100) + 'px'
  }
}

async function handleSend() {
  const text = inputText.value.trim()
  if ((!text && pendingContexts.value.length === 0) || store.streaming) return

  let fullMessage = text
  if (pendingContexts.value.length > 0) {
    const ctxSummary = pendingContexts.value.map(c =>
      `\n\n--- ${c.fileName} ---\n\`\`\`${c.language}\n${c.content}\n\`\`\``
    ).join('')
    fullMessage = text + ctxSummary
  }

  inputText.value = ''
  if (inputRef.value) inputRef.value.style.height = 'auto'
  pendingContexts.value = []

  await store.sendMessage(fullMessage)
}

function handleNewChat() {
  store.createConversation()
  inputText.value = ''
  pendingContexts.value = []
  showHistoryPanel.value = false
}

function handleSwitchConv(id: string) {
  store.switchConversation(id)
  showHistoryPanel.value = false
}

function handleDeleteConv(id: string) {
  store.deleteConversation(id)
}

function hasCodeBlock(content: string): boolean {
  return /```[\s\S]*?```/.test(content)
}

function copyContent(content: string) {
  navigator.clipboard.writeText(content).catch(() => {})
}

function applyCode(content: string) {
  const blocks = store.extractCodeBlocks(content)
  if (blocks.length > 0) {
    window.dispatchEvent(new CustomEvent('ide:apply-code', { detail: { blocks, content } }))
  }
}
</script>

<style scoped>
.ai-chat-panel {
  background: #1a1a1a;
  border-left: 1px solid #2a2a2a;
  display: flex;
  flex-direction: column;
  flex-shrink: 0;
  overflow: hidden;
  font-family: var(--font-sans);
  position: relative;
}

/* Resize Handle */
.resize-handle {
  position: absolute;
  top: 0;
  left: 0;
  bottom: 0;
  width: 4px;
  cursor: col-resize;
  z-index: 5;
  transition: background 0.15s;
}

.resize-handle:hover,
.resize-handle:active {
  background: var(--accent-blue, #0078d4);
}

/* Header */
.panel-header {
  height: 32px;
  display: flex;
  align-items: center;
  justify-content: space-between;
  padding: 0 12px;
  border-bottom: 1px solid #2a2a2a;
  flex-shrink: 0;
}

.header-actions {
  display: flex;
  gap: 2px;
}

.icon-btn {
  width: 24px;
  height: 24px;
  display: flex;
  align-items: center;
  justify-content: center;
  border: none;
  background: transparent;
  color: #999999;
  cursor: pointer;
  border-radius: 4px;
  transition: all 0.15s;
}

.icon-btn:hover {
  background: #2a2a2a;
  color: #ffffff;
}

.icon-btn svg {
  width: 14px;
  height: 14px;
}

/* Main Content */
.main-content {
  flex: 1;
  overflow-y: auto;
  display: flex;
  flex-direction: column;
  position: relative;
}

/* Empty State */
.empty-state {
  flex: 1;
  display: flex;
  flex-direction: column;
  align-items: center;
  justify-content: center;
  padding: 40px 24px;
  gap: 12px;
}

.empty-icon-wrapper {
  width: 64px;
  height: 64px;
  background: #2a2a2a;
  border-radius: 12px;
  display: flex;
  align-items: center;
  justify-content: center;
  color: #818CF8;
  margin-bottom: 8px;
}

.empty-title {
  font-size: 18px;
  font-weight: 600;
  color: #ffffff;
  margin: 0;
}

.empty-desc {
  font-size: 13px;
  color: #888888;
  margin: 0;
  text-align: center;
  line-height: 1.5;
}

/* Messages List */
.messages-list {
  flex: 1;
  overflow-y: auto;
  padding: 12px;
  display: flex;
  flex-direction: column;
  gap: 12px;
}

.message-row {
  display: flex;
  gap: 8px;
  align-items: flex-start;
}

.message-row.user {
  flex-direction: row-reverse;
}

.message-avatar {
  flex-shrink: 0;
  width: 24px;
  height: 24px;
  display: flex;
  align-items: center;
  justify-content: center;
}

.avatar-ai {
  width: 22px;
  height: 22px;
  border-radius: 4px;
  background: #818CF8;
  color: #fff;
  font-size: 10px;
  font-weight: 700;
  display: flex;
  align-items: center;
  justify-content: center;
}

.avatar-user {
  width: 22px;
  height: 22px;
  border-radius: 4px;
  background: #3a3a3a;
  color: #ffffff;
  font-size: 10px;
  font-weight: 700;
  display: flex;
  align-items: center;
  justify-content: center;
}

.message-body {
  max-width: 85%;
  min-width: 0;
}

.message-row.user .message-body {
  display: flex;
  flex-direction: column;
  align-items: flex-end;
}

/* Markdown Body */
.markdown-body {
  font-size: 13px;
  line-height: 1.5;
  color: #e0e0e0;
  word-break: break-word;
}

.markdown-body :deep(p) { margin: 0 0 8px 0; }
.markdown-body :deep(p:last-child) { margin-bottom: 0; }
.markdown-body :deep(pre) {
  background: #0d1117;
  border-radius: 6px;
  padding: 10px 12px;
  overflow-x: auto;
  margin: 8px 0;
  font-size: 12px;
  line-height: 1.4;
}
.markdown-body :deep(code) {
  font-family: ui-monospace, "SF Mono", Menlo, Consolas, monospace;
}
.markdown-body :deep(:not(pre) > code) {
  background: #2d2d2d;
  padding: 1px 5px;
  border-radius: 3px;
  font-size: 12px;
}
.markdown-body :deep(.hljs-keyword) { color: #ff7b72; }
.markdown-body :deep(.hljs-string) { color: #a5d6ff; }
.markdown-body :deep(.hljs-comment) { color: #8b949e; }
.markdown-body :deep(.hljs-function) { color: #d2a8ff; }
.markdown-body :deep(.hljs-number) { color: #79c0ff; }

/* Message Actions */
.msg-actions {
  display: flex;
  gap: 4px;
  margin-top: 6px;
  opacity: 0;
  transition: opacity 0.15s;
}

.message-row:hover .msg-actions {
  opacity: 1;
}

.action-btn {
  display: inline-flex;
  align-items: center;
  gap: 3px;
  padding: 2px 8px;
  border: 1px solid #3a3a3a;
  border-radius: 4px;
  background: transparent;
  color: #999999;
  font-size: 11px;
  cursor: pointer;
  transition: all 0.15s;
  font-family: var(--font-sans);
}

.action-btn:hover {
  background: #2a2a2a;
  color: #ffffff;
  border-color: #555;
}

/* Thinking Dots */
.thinking-dots {
  display: flex;
  gap: 4px;
  padding: 8px 0;
}

.thinking-dots span {
  width: 6px;
  height: 6px;
  border-radius: 50%;
  background: #666666;
  animation: bounce 1.4s infinite ease-in-out both;
}

.thinking-dots span:nth-child(1) { animation-delay: -0.32s; }
.thinking-dots span:nth-child(2) { animation-delay: -0.16s; }

@keyframes bounce {
  0%, 80%, 100% { transform: scale(0); }
  40% { transform: scale(1); }
}

/* Input Section */
.input-section {
  border-top: 1px solid #2a2a2a;
  flex-shrink: 0;
}

.input-container {
  padding: 0 12px;
  border-bottom: 1px solid #2a2a2a;
}

.chat-input {
  width: 100%;
  border: none;
  background: transparent;
  color: #e0e0e0;
  font-size: 13px;
  font-family: var(--font-sans);
  padding: 10px 0;
  resize: none;
  outline: none;
  min-height: 20px;
  max-height: 120px;
  line-height: 1.5;
  box-sizing: border-box;
}

.chat-input::placeholder {
  color: #666666;
}

.chat-input:disabled {
  opacity: 0.6;
}

/* Pending Contexts */
.pending-contexts {
  display: flex;
  flex-wrap: wrap;
  gap: 4px;
  padding: 6px 0 2px;
}

.pending-tag {
  display: inline-flex;
  align-items: center;
  gap: 4px;
  padding: 2px 6px 2px 8px;
  background: rgba(99, 102, 241, 0.15);
  border: 1px solid rgba(99, 102, 241, 0.3);
  border-radius: 4px;
  font-size: 11px;
  color: #818CF8;
  white-space: nowrap;
}

.tag-remove {
  display: flex;
  align-items: center;
  justify-content: center;
  background: transparent;
  border: none;
  color: #818CF8;
  cursor: pointer;
  padding: 0;
  margin-left: 2px;
  opacity: 0.7;
  transition: opacity 0.1s;
}

.tag-remove:hover {
  opacity: 1;
}

/* Input Toolbar */
.input-toolbar {
  display: flex;
  align-items: center;
  justify-content: space-between;
  padding: 8px 12px;
  gap: 8px;
}

.toolbar-left,
.toolbar-right {
  display: flex;
  align-items: center;
  gap: 4px;
}

.toolbar-center {
  flex: 1;
  display: flex;
  justify-content: center;
}

.tool-btn {
  width: 28px;
  height: 28px;
  display: flex;
  align-items: center;
  justify-content: center;
  background: transparent;
  border: none;
  color: #999999;
  cursor: pointer;
  border-radius: 4px;
  transition: all 0.15s;
}

.tool-btn:hover {
  background: #2a2a2a;
  color: #ffffff;
}

.tool-btn-text {
  font-size: 14px;
  font-weight: 600;
}

.sparkle-btn {
  color: #FBBF24;
}

.sparkle-btn:hover {
  color: #FCD34D;
}

/* Model Selector */
.model-selector {
  position: relative;
}

.model-selector-btn {
  display: flex;
  align-items: center;
  gap: 3px;
  height: 26px;
  background: transparent;
  border: none;
  color: #cccccc;
  font-size: 11px;
  padding: 0 4px;
  cursor: pointer;
  font-family: var(--font-sans);
  white-space: nowrap;
}

.model-selector-btn:hover {
  color: #ffffff;
}

.model-selector-btn svg {
  width: 10px;
  height: 10px;
  flex-shrink: 0;
}

.model-dropdown {
  position: absolute;
  bottom: 100%;
  left: 50%;
  transform: translateX(-50%);
  margin-bottom: 4px;
  background: #2d2d2d;
  border: 1px solid #3a3a3a;
  border-radius: 6px;
  padding: 4px 0;
  min-width: 120px;
  box-shadow: 0 4px 12px rgba(0, 0, 0, 0.4);
  z-index: 30;
}

.model-dropdown-item {
  padding: 6px 14px;
  font-size: 12px;
  color: #cccccc;
  cursor: pointer;
  white-space: nowrap;
  transition: background 0.1s;
}

.model-dropdown-item:hover {
  background: #3a3a3a;
  color: #ffffff;
}

.model-dropdown-item.active {
  color: #818CF8;
}

/* Send Button */
.send-btn {
  width: 32px;
  height: 32px;
  display: flex;
  align-items: center;
  justify-content: center;
  border: none;
  border-radius: 6px;
  background: #10b981;
  color: #fff;
  cursor: pointer;
  transition: all 0.15s;
  flex-shrink: 0;
}

.send-btn:hover:not(:disabled) {
  background: #059669;
}

.send-btn:disabled {
  opacity: 0.4;
  cursor: not-allowed;
}

.send-btn svg {
  width: 16px;
  height: 16px;
}

.abort-btn {
  width: 32px;
  height: 32px;
  display: flex;
  align-items: center;
  justify-content: center;
  border: none;
  border-radius: 6px;
  background: rgba(244, 135, 113, 0.15);
  color: #f48771;
  cursor: pointer;
  transition: all 0.15s;
  flex-shrink: 0;
}

.abort-btn:hover {
  background: rgba(244, 135, 113, 0.25);
}

.abort-btn svg {
  width: 14px;
  height: 14px;
}

/* History Panel Overlay */
.history-panel-overlay {
  position: absolute;
  top: 0;
  left: 0;
  right: 0;
  bottom: 0;
  background: rgba(0, 0, 0, 0.5);
  z-index: 20;
  display: flex;
  align-items: flex-start;
  justify-content: center;
  padding-top: 40px;
}

.history-panel {
  width: 100%;
  max-height: calc(100% - 48px);
  background: #1e1e1e;
  border: 1px solid #3a3a3a;
  border-radius: 8px;
  display: flex;
  flex-direction: column;
  overflow: hidden;
  margin: 0 8px;
  box-shadow: 0 8px 24px rgba(0, 0, 0, 0.4);
}

.history-panel-header {
  height: 36px;
  display: flex;
  align-items: center;
  justify-content: space-between;
  padding: 0 12px;
  border-bottom: 1px solid #2a2a2a;
  flex-shrink: 0;
}

.history-panel-title {
  font-size: 13px;
  font-weight: 600;
  color: #ffffff;
}

.history-panel-list {
  flex: 1;
  overflow-y: auto;
  padding: 8px 0;
}

.history-group {
  margin-bottom: 4px;
}

.history-group-label {
  padding: 6px 12px 4px;
  font-size: 11px;
  font-weight: 600;
  color: #888888;
  text-transform: uppercase;
  letter-spacing: 0.3px;
}

.history-panel-item {
  display: flex;
  align-items: center;
  gap: 8px;
  padding: 6px 12px;
  cursor: pointer;
  transition: background 0.1s;
}

.history-panel-item:hover {
  background: #2a2a2a;
}

.history-panel-item.active {
  background: #094771;
}

.history-panel-item-dot {
  width: 6px;
  height: 6px;
  border-radius: 50%;
  background: #555555;
  flex-shrink: 0;
}

.history-panel-item-dot.active {
  background: #818CF8;
}

.history-panel-item-title {
  flex: 1;
  font-size: 12px;
  color: #cccccc;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.history-panel-item.active .history-panel-item-title {
  color: #ffffff;
}

.history-panel-item-delete {
  display: flex;
  align-items: center;
  justify-content: center;
  width: 20px;
  height: 20px;
  border: none;
  background: transparent;
  color: #666666;
  cursor: pointer;
  border-radius: 3px;
  flex-shrink: 0;
  opacity: 0;
  transition: all 0.1s;
}

.history-panel-item:hover .history-panel-item-delete {
  opacity: 1;
}

.history-panel-item-delete:hover {
  background: rgba(244, 113, 113, 0.15);
  color: #f47171;
}

.history-panel-empty {
  padding: 24px 12px;
  text-align: center;
  font-size: 12px;
  color: #666666;
}
</style>

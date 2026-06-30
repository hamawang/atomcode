<template>
  <div class="chat-messages" ref="messagesEl">
    <div class="messages-inner">
      <div
        v-for="(msg, idx) in messages"
        :key="msg.id"
        class="message-block"
        :class="msg.role"
      >
        <!-- 思考过程（可折叠）— 仅当存在 reasoning 内容时显示 -->
        <div
          v-if="getReasoning(msg)"
          class="reasoning-block"
          :class="{ streaming: isReasoningStreaming(msg, idx) }"
        >
          <button class="reasoning-toggle" @click="toggleReasoning(msg.id)">
            <svg
              class="caret"
              :class="{ open: isReasoningOpen(msg.id) }"
              viewBox="0 0 24 24"
              fill="none"
              stroke="currentColor"
              stroke-width="2"
              width="12"
              height="12"
            >
              <polyline points="9 18 15 12 9 6"/>
            </svg>
            <span class="reasoning-label">
              {{ isReasoningStreaming(msg, idx) ? '思考中' : '已思考' }}
            </span>
            <span v-if="getDuration(msg)" class="reasoning-duration">
              {{ getDuration(msg) }}s
            </span>
          </button>
          <div v-show="isReasoningOpen(msg.id)" class="reasoning-content">
            {{ getReasoning(msg) }}
          </div>
        </div>

        <!-- 消息正文 -->
        <div class="message-content">
          <div
            v-if="streaming && idx === messages.length - 1 && msg.role === 'assistant' && !getContent(msg) && !getReasoning(msg)"
            class="thinking-dots"
          >
            <span></span><span></span><span></span>
          </div>
          <div
            v-else-if="getContent(msg)"
            class="markdown-body"
            v-html="renderMarkdown(getContent(msg))"
          ></div>
        </div>

        <!-- 操作栏（默认隐藏，悬浮显示） -->
        <div v-if="getContent(msg)" class="message-actions">
          <button class="action-btn" @click="copyContent(getContent(msg)!)" title="复制">
            <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" width="12" height="12">
              <rect x="9" y="9" width="13" height="13" rx="2" ry="2"/>
              <path d="M5 15H4a2 2 0 0 1-2-2V4a2 2 0 0 1 2-2h9a2 2 0 0 1 2 2v1"/>
            </svg>
            <span>复制</span>
          </button>
          <span v-if="getDuration(msg)" class="action-elapsed">
            耗时 {{ getDuration(msg) }}s
          </span>
        </div>
      </div>
    </div>
  </div>
</template>

<script setup lang="ts">
import { ref, watch, nextTick, reactive } from 'vue'
import { marked } from 'marked'
import hljs from 'highlight.js'

marked.setOptions({
  breaks: true,
  gfm: true,
})

interface DisplayMessage {
  id: string
  role: string
  content: string
  reasoning?: string
  streamingContent?: string
  streamingReasoning?: string
  duration?: number
}

const props = defineProps<{
  messages: DisplayMessage[]
  streaming?: boolean
}>()

const messagesEl = ref<HTMLElement | null>(null)

// 思考块展开状态：key = msg.id, value = 是否展开
const reasoningOpenMap = reactive<Record<string, boolean>>({})

function isReasoningStreaming(msg: DisplayMessage, idx: number): boolean {
  return !!(props.streaming && idx === props.messages.length - 1 && msg.role === 'assistant' && msg.streamingReasoning)
}

function getReasoning(msg: DisplayMessage): string {
  return msg.reasoning || msg.streamingReasoning || ''
}

function getContent(msg: DisplayMessage): string {
  return msg.content || msg.streamingContent || ''
}

function getDuration(msg: DisplayMessage): number | undefined {
  return msg.duration
}

function isReasoningOpen(id: string): boolean {
  // 流式过程中默认展开；完成后默认折叠
  const msg = props.messages.find(m => m.id === id)
  if (!msg) return false
  const idx = props.messages.indexOf(msg)
  if (isReasoningStreaming(msg, idx)) return true
  // 完成后：用户未交互过则默认折叠
  if (reasoningOpenMap[id] === undefined) return false
  return reasoningOpenMap[id]
}

function toggleReasoning(id: string) {
  reasoningOpenMap[id] = !isReasoningOpen(id)
}

watch(() => props.messages.length, async () => {
  await nextTick()
  if (messagesEl.value) {
    messagesEl.value.scrollTop = messagesEl.value.scrollHeight
  }
})

// 流式内容变化时也滚动到底部
watch(() => props.messages[props.messages.length - 1], async () => {
  await nextTick()
  if (messagesEl.value) {
    messagesEl.value.scrollTop = messagesEl.value.scrollHeight
  }
}, { deep: true })

function decodeHtml(s: string): string {
  return s.replace(/&amp;/g, '&').replace(/&lt;/g, '<').replace(/&gt;/g, '>').replace(/&quot;/g, '"').replace(/&#39;/g, "'")
}

function renderMarkdown(text: string) {
  if (!text) return ''
  try {
    const html = marked.parse(text, { async: false }) as string
    return html.replace(
      /<pre><code class="language-(\w*)">([\s\S]*?)<\/code><\/pre>/g,
      (_match, lang, code) => {
        const decoded = decodeHtml(code)
        let highlighted: string
        try {
          highlighted = lang && hljs.getLanguage(lang)
            ? hljs.highlight(decoded, { language: lang }).value
            : hljs.highlightAuto(decoded).value
        } catch {
          highlighted = code
        }
        return `<pre><code class="hljs language-${lang}">${highlighted}</code></pre>`
      }
    )
  } catch {
    return text
  }
}

async function copyContent(text: string) {
  try {
    await navigator.clipboard.writeText(text)
  } catch {
    // ignore
  }
}
</script>

<style scoped>
.chat-messages {
  flex: 1;
  overflow-y: auto;
  width: 100%;
  padding: 32px 0 0;
}

.messages-inner {
  max-width: 820px;
  margin: 0 auto;
  padding: 0 24px;
  box-sizing: border-box;
}

.message-block {
  padding: 16px 0;
  position: relative;
}

.message-block + .message-block {
  border-top: 1px solid transparent;
}

/* 消息正文 — 居中、无头像、无气泡 */
.message-content {
  width: 100%;
  line-height: 1.7;
  font-size: 14px;
  color: #e6edf3;
  text-align: left;
}

/* 用户消息：单行气泡框，hover 展开 */
.message-block.user .message-content {
  display: inline-block;
  max-width: 100%;
  padding: 8px 14px;
  background: rgba(110, 118, 129, 0.08);
  border: 1px solid var(--border-default);
  border-radius: 12px;
  white-space: nowrap;
  overflow: hidden;
  text-overflow: ellipsis;
  vertical-align: top;
  cursor: text;
}

.message-block.user:hover .message-content {
  white-space: normal;
  word-break: break-word;
  overflow: visible;
  background: rgba(110, 118, 129, 0.12);
  border-color: #484f58;
}

.message-block.user:hover .message-content .markdown-body {
  white-space: normal;
}

.markdown-body :deep(p) { margin: 0 0 10px 0; }
.markdown-body :deep(p:last-child) { margin-bottom: 0; }
.markdown-body :deep(pre) {
  border: 1px solid var(--border-subtle);
  border-radius: 8px;
  padding: 12px;
  overflow-x: auto;
  margin: 8px 0;
  font-size: 13px;
  background: #0d1117;
}
.markdown-body :deep(code) {
  font-family: 'JetBrains Mono', 'Fira Code', Consolas, monospace;
}
.markdown-body :deep(:not(pre) > code) {
  background: rgba(88, 132, 255, 0.1);
  color: #79c0ff;
  padding: 2px 6px;
  border-radius: 4px;
  font-size: 0.9em;
}
.markdown-body :deep(ul), .markdown-body :deep(ol) {
  padding-left: 20px;
  margin: 8px 0;
}
.markdown-body :deep(li) {
  margin: 4px 0;
}
.markdown-body :deep(.hljs-keyword) { color: #ff7b72; }
.markdown-body :deep(.hljs-string) { color: #a5d6ff; }
.markdown-body :deep(.hljs-comment) { color: #8b949e; }
.markdown-body :deep(.hljs-function) { color: #d2a8ff; }
.markdown-body :deep(.hljs-number) { color: #79c0ff; }

/* 思考过程块 */
.reasoning-block {
  margin-bottom: 10px;
  padding: 8px 12px;
  background: rgba(110, 118, 129, 0.08);
  border-left: 2px solid #6e7681;
  border-radius: 4px;
  font-size: 13px;
}

.reasoning-block.streaming {
  border-left-color: #818CF8;
  background: rgba(129, 140, 248, 0.06);
}

.reasoning-toggle {
  display: inline-flex;
  align-items: center;
  gap: 6px;
  background: transparent;
  border: none;
  color: #8b949e;
  cursor: pointer;
  font-size: 13px;
  font-family: var(--font-sans);
  padding: 0;
  transition: color 0.15s;
}

.reasoning-toggle:hover {
  color: #c9d1d9;
}

.reasoning-block.streaming .reasoning-toggle {
  color: #818CF8;
}

.caret {
  transition: transform 0.15s;
  flex-shrink: 0;
}

.caret.open {
  transform: rotate(90deg);
}

.reasoning-label {
  font-weight: 500;
}

.reasoning-duration {
  color: #6e7681;
  font-size: 12px;
  margin-left: 4px;
}

.reasoning-content {
  margin-top: 8px;
  padding-top: 8px;
  border-top: 1px solid rgba(110, 118, 129, 0.2);
  color: #8b949e;
  line-height: 1.6;
  white-space: pre-wrap;
  word-break: break-word;
  font-size: 13px;
}

/* 操作栏 — 默认隐藏，悬浮显示 */
.message-actions {
  display: flex;
  align-items: center;
  gap: 12px;
  margin-top: 8px;
  opacity: 0;
  transition: opacity 0.15s;
  pointer-events: none;
}

.message-block:hover .message-actions {
  opacity: 1;
  pointer-events: auto;
}

.action-btn {
  display: inline-flex;
  align-items: center;
  gap: 4px;
  padding: 3px 8px;
  border: none;
  background: transparent;
  color: #6e7681;
  font-size: 12px;
  font-family: var(--font-sans);
  cursor: pointer;
  border-radius: 4px;
  transition: all 0.15s;
}

.action-btn:hover {
  background: var(--bg-hover);
  color: #c9d1d9;
}

.action-btn svg {
  flex-shrink: 0;
}

.action-elapsed {
  color: #6e7681;
  font-size: 12px;
  font-family: var(--font-sans);
}

/* 加载动画 */
.thinking-dots {
  display: flex;
  gap: 4px;
  padding: 8px 0;
}
.thinking-dots span {
  width: 7px; height: 7px;
  background: #6e7681;
  border-radius: 50%;
  animation: bounce 1.2s infinite ease-in-out;
}
.thinking-dots span:nth-child(2) { animation-delay: 0.15s; }
.thinking-dots span:nth-child(3) { animation-delay: 0.3s; }

@keyframes bounce {
  0%, 80%, 100% { transform: scale(0.6); opacity: 0.5; }
  40% { transform: scale(1); opacity: 1; }
}
</style>

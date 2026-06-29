<template>
  <div class="chat-messages" ref="messagesEl">
    <div class="messages-inner">
      <div v-for="(msg, idx) in messages" :key="msg.id" class="message-row" :class="msg.role">
        <div class="message-avatar" v-if="msg.role === 'assistant'">
          <span class="avatar-ai">AI</span>
        </div>
        <div class="message-avatar" v-else-if="msg.role === 'user'">
          <span class="avatar-user">我</span>
        </div>
        <div class="message-body">
          <div class="markdown-body" v-html="renderMarkdown(msg.content)"></div>
        </div>
      </div>
      <div v-if="streaming && messages[messages.length - 1]?.role !== 'assistant'" class="message-row assistant">
        <div class="message-avatar"><span class="avatar-ai">AI</span></div>
        <div class="message-body"><div class="thinking-dots"><span></span><span></span><span></span></div></div>
      </div>
    </div>
  </div>
</template>

<script setup lang="ts">
import { ref, watch, nextTick } from 'vue'
import { marked } from 'marked'
import hljs from 'highlight.js'

marked.setOptions({
  highlight: (code, lang) => {
    try {
      return lang && hljs.getLanguage(lang)
        ? hljs.highlight(code, { language: lang }).value
        : hljs.highlightAuto(code).value
    } catch { return code }
  },
  breaks: true,
  gfm: true
})

const props = defineProps<{
  messages: { id: string; role: string; content: string }[]
  streaming?: boolean
}>()

const messagesEl = ref<HTMLElement | null>(null)

watch(() => props.messages.length, async () => {
  await nextTick()
  if (messagesEl.value) {
    messagesEl.value.scrollTop = messagesEl.value.scrollHeight
  }
})

function renderMarkdown(text: string) {
  try {
    return marked.parse(text) as string
  } catch {
    return text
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
}

.message-row {
  display: flex;
  gap: 16px;
  padding: 12px 0;
}

.message-row.user {
  flex-direction: row-reverse;
}

.message-avatar {
  flex-shrink: 0;
}

.avatar-ai, .avatar-user {
  width: 32px;
  height: 32px;
  border-radius: 8px;
  display: inline-flex;
  align-items: center;
  justify-content: center;
  font-weight: 600;
  font-size: 13px;
}

.avatar-ai {
  background: linear-gradient(135deg, #58a6ff 0%, #bc8cff 100%);
  color: #fff;
}

.avatar-user {
  background: #21262d;
  color: #e6edf3;
  border: 1px solid #30363d;
}

.message-body {
  max-width: calc(100% - 48px);
  min-width: 0;
  line-height: 1.7;
  font-size: 14px;
  color: #e6edf3;
}

.message-row.user .message-body {
  text-align: right;
}

.message-row.user .markdown-body {
  display: inline-block;
  text-align: left;
  background: #21262d;
  border: 1px solid #30363d;
  padding: 10px 14px;
  border-radius: 12px;
}

.markdown-body :deep(p) { margin: 0 0 10px 0; }
.markdown-body :deep(p:last-child) { margin-bottom: 0; }
.markdown-body :deep(pre) {
  background: #0d1117;
  border: 1px solid #21262d;
  border-radius: 8px;
  padding: 12px;
  overflow-x: auto;
  margin: 8px 0;
  font-size: 13px;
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

/**
 * IDE 模式 AI 会话 Store — 独立于 Work 模式的对话管理
 * localStorage 持久化，复用 streamChat 做流式请求
 */
import { ref, computed } from 'vue'
import { defineStore } from 'pinia'
import { api, streamChat } from '@/api/client'
import { useChatStore } from './chat'

// ── 数据模型 ──

export interface IdeContext {
  filePath?: string
  fileLanguage?: string
  fileContent?: string
  selection?: {
    content: string
    startLine: number
    endLine: number
  }
}

export interface IdeMessage {
  id: string
  role: 'user' | 'assistant'
  content: string
  reasoning?: string
  streamingContent?: string
  streamingReasoning?: string
  duration?: number
  context?: IdeContext
  created_at: string
}

export interface IdeConversation {
  id: string
  title: string
  messages: IdeMessage[]
  backendConvId?: string  // 后端数据库中的会话 ID
  created_at: string
  updated_at: string
}

const STORAGE_KEY = 'ckun-ide-conversations'
const FOLDER_KEY = 'ckun-ide-last-folder'
const MAX_FILE_LINES = 2000

function loadConversations(): IdeConversation[] {
  try {
    const raw = localStorage.getItem(STORAGE_KEY)
    return raw ? JSON.parse(raw) : []
  } catch {
    return []
  }
}

function saveConversations(convs: IdeConversation[]) {
  localStorage.setItem(STORAGE_KEY, JSON.stringify(convs))
}

function loadLastFolderPath(): string | null {
  try {
    return localStorage.getItem(FOLDER_KEY)
  } catch {
    return null
  }
}

function saveLastFolderPath(path: string | null) {
  if (path) {
    localStorage.setItem(FOLDER_KEY, path)
  } else {
    localStorage.removeItem(FOLDER_KEY)
  }
}

function genId(): string {
  return Math.random().toString(36).slice(2, 10) + Date.now().toString(36)
}

function truncateContent(content: string, maxLines: number): string {
  const lines = content.split('\n')
  if (lines.length <= maxLines) return content
  return lines.slice(0, maxLines).join('\n') + `\n\n... (${lines.length - maxLines} more lines truncated)`
}

export const useIdeStore = defineStore('ide', () => {
  // ─ State ──
  const conversations = ref<IdeConversation[]>(loadConversations())
  const currentConvId = ref<string | null>(null)
  const streaming = ref(false)
  const showAiPanel = ref(false)
  const lastFolderPath = ref<string | null>(loadLastFolderPath())

  function toggleAiPanel() {
    showAiPanel.value = !showAiPanel.value
  }

  function setLastFolderPath(path: string | null) {
    lastFolderPath.value = path
    saveLastFolderPath(path)
  }

  // ── Computed ──
  const currentConversation = computed(() =>
    conversations.value.find((c) => c.id === currentConvId.value) ?? null
  )

  const messages = computed(() => currentConversation.value?.messages ?? [])

  let abortFn: (() => void) | null = null

  // ── CodeEditor 引用（由 IdeView 注入） ──
  let codeEditorRef: any = null

  function setCodeEditor(ref: any) {
    codeEditorRef = ref
  }

  function buildContext(): IdeContext | undefined {
    if (!codeEditorRef?.getActiveFile) return undefined
    const file = codeEditorRef.getActiveFile()
    if (!file) return undefined

    const ctx: IdeContext = {
      filePath: file.path,
      fileLanguage: file.language,
      fileContent: truncateContent(file.content, MAX_FILE_LINES),
    }

    const sel = codeEditorRef.getSelection?.()
    if (sel && sel.content.trim()) {
      ctx.selection = sel
    }

    return ctx
  }

  function buildSystemPrompt(ctx?: IdeContext): string {
    let prompt = '你是一个专业的编程助手，请用中文回答。'
    if (ctx?.filePath) {
      prompt += `\n\n用户当前正在编辑文件：${ctx.filePath}`
      if (ctx.fileLanguage) prompt += `（${ctx.fileLanguage}）`
      prompt += '。请根据该文件的上下文回答问题。'
    }
    if (ctx?.selection?.content) {
      prompt += `\n\n用户选中了第 ${ctx.selection.startLine}-${ctx.selection.endLine} 行的代码，请针对以下选中代码进行操作：\n\`\`\`${ctx.fileLanguage || ''}\n${ctx.selection.content}\n\`\`\``
    } else if (ctx?.fileContent) {
      prompt += `\n\n当前文件内容：\n\`\`\`${ctx.fileLanguage || ''}\n${ctx.fileContent}\n\`\`\``
    }
    return prompt
  }

  // ── Actions ──

  function createConversation(title?: string): IdeConversation {
    const conv: IdeConversation = {
      id: genId(),
      title: title || 'New Chat',
      messages: [],
      created_at: new Date().toISOString(),
      updated_at: new Date().toISOString(),
    }
    conversations.value.unshift(conv)
    currentConvId.value = conv.id
    saveConversations(conversations.value)
    return conv
  }

  function switchConversation(id: string) {
    currentConvId.value = id
  }

  function deleteConversation(id: string) {
    conversations.value = conversations.value.filter((c) => c.id !== id)
    if (currentConvId.value === id) {
      currentConvId.value = conversations.value[0]?.id ?? null
    }
    saveConversations(conversations.value)
  }

  function updateConversationTitle(id: string, title: string) {
    const conv = conversations.value.find((c) => c.id === id)
    if (conv) {
      conv.title = title
      saveConversations(conversations.value)
    }
  }

  async function sendMessage(content: string, context?: IdeContext) {
    if (streaming.value || !content.trim()) return

    const chatStore = useChatStore()
    if (chatStore.models.length === 0) return

    // 确保有当前会话
    if (!currentConvId.value) {
      const title = content.slice(0, 30) + (content.length > 30 ? '...' : '')
      createConversation(title)
    }

    const conv = currentConversation.value
    if (!conv) return

    // 如果没有传入 context，自动构建
    const ctx = context ?? buildContext()

    // 确保后端有对应会话（stream_chat 需要数据库中存在的 conversation_id）
    if (!conv.backendConvId) {
      try {
        const backendConv = await api.createConversation(conv.title)
        conv.backendConvId = backendConv.id
        saveConversations(conversations.value)
      } catch (e) {
        console.error('[ideStore] Failed to create backend conversation:', e)
        return
      }
    }

    // 添加用户消息（本地 UI）
    const userMsg: IdeMessage = {
      id: genId(),
      role: 'user',
      content,
      context: ctx,
      created_at: new Date().toISOString(),
    }
    conv.messages.push(userMsg)

    // 添加助手占位消息
    const assistantMsg: IdeMessage = {
      id: genId(),
      role: 'assistant',
      content: '',
      streamingContent: '',
      streamingReasoning: '',
      created_at: new Date().toISOString(),
    }
    conv.messages.push(assistantMsg)

    // 自动标题（第一条消息时）
    if (conv.messages.length <= 2 && conv.title === 'New Chat') {
      conv.title = content.slice(0, 30) + (content.length > 30 ? '...' : '')
    }

    conv.updated_at = new Date().toISOString()
    saveConversations(conversations.value)

    // 构建 system prompt（包含文件上下文）
    const systemPrompt = buildSystemPrompt(ctx)

    // 发起流式请求
    streaming.value = true
    const modelId = chatStore.selectedModelId
    const streamStartTime = Date.now()

    abortFn = streamChat({
      message: content,
      conversationId: conv.backendConvId!,
      modelId,
      enableThinking: chatStore.selectedModel?.supports_thinking ?? false,
      systemPrompt,
      onContent: (token) => {
        const last = conv.messages[conv.messages.length - 1]
        if (last && last.role === 'assistant') {
          last.streamingContent = (last.streamingContent || '') + token
        }
      },
      onReasoning: (token) => {
        const last = conv.messages[conv.messages.length - 1]
        if (last && last.role === 'assistant') {
          last.streamingReasoning = (last.streamingReasoning || '') + token
        }
      },
      onError: (err) => {
        streaming.value = false
        abortFn = null
        const last = conv.messages[conv.messages.length - 1]
        if (last && last.role === 'assistant') {
          last.duration = Math.round(((Date.now() - streamStartTime) / 1000) * 10) / 10
          last.content = last.streamingContent || ''
          last.reasoning = last.streamingReasoning || undefined
          last.streamingContent = undefined
          last.streamingReasoning = undefined
          if (!last.content) {
            last.content = `错误: ${err}`
          }
        }
        saveConversations(conversations.value)
      },
      onDone: () => {
        streaming.value = false
        abortFn = null
        const last = conv.messages[conv.messages.length - 1]
        if (last && last.role === 'assistant') {
          last.duration = Math.round(((Date.now() - streamStartTime) / 1000) * 10) / 10
          last.content = last.streamingContent || ''
          last.reasoning = last.streamingReasoning || undefined
          last.streamingContent = undefined
          last.streamingReasoning = undefined
        }
        conv.updated_at = new Date().toISOString()
        saveConversations(conversations.value)
      },
    })
  }

  /** 发送 AI 快捷操作（解释/重构/注释等） */
  async function sendQuickAction(action: string, selection: { content: string; startLine: number; endLine: number }) {
    const file = codeEditorRef?.getActiveFile?.()
    const ctx: IdeContext = {
      filePath: file?.path,
      fileLanguage: file?.language,
      fileContent: file ? truncateContent(file.content, MAX_FILE_LINES) : undefined,
      selection,
    }
    await sendMessage(action, ctx)
  }

  function abortStream() {
    if (abortFn) {
      abortFn()
      abortFn = null
      streaming.value = false
      const conv = currentConversation.value
      if (conv) {
        const last = conv.messages[conv.messages.length - 1]
        if (last && last.role === 'assistant') {
          last.content = last.streamingContent || '(已中止)'
          last.reasoning = last.streamingReasoning || undefined
          last.streamingContent = undefined
          last.streamingReasoning = undefined
        }
        saveConversations(conversations.value)
      }
    }
  }

  /** 从 AI 回复中提取代码块 */
  function extractCodeBlocks(content: string): Array<{ language: string; code: string }> {
    const blocks: Array<{ language: string; code: string }> = []
    const regex = /```(\w*)\n([\s\S]*?)```/g
    let match
    while ((match = regex.exec(content)) !== null) {
      blocks.push({
        language: match[1] || 'text',
        code: match[2].trim(),
      })
    }
    return blocks
  }

  return {
    conversations,
    currentConvId,
    currentConversation,
    messages,
    streaming,
    showAiPanel,
    lastFolderPath,
    toggleAiPanel,
    setCodeEditor,
    setLastFolderPath,
    createConversation,
    switchConversation,
    deleteConversation,
    sendMessage,
    sendQuickAction,
    abortStream,
    extractCodeBlocks,
  }
})

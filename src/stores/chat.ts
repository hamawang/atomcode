/**
 * 聊天 Pinia Store — 消息、会话、模型选择
 */
import { ref, computed, watch } from 'vue'
import { defineStore } from 'pinia'
import {
  api,
  streamChat,
  type Conversation,
  type Message,
  type ModelConfig,
  type Workspace,
} from '@/api/client'
import { useAppStore } from './app'
import { useSkillStore } from './skills'

export interface ChatMessage extends Message {
  /** 流式输出时实时累积的内容 */
  streamingContent?: string
  /** 流式输出时的推理内容 */
  streamingReasoning?: string
  /** 流式耗时（秒，保留1位小数） */
  duration?: number
}

export const useChatStore = defineStore('chat', () => {
  // ── State ──
  const conversations = ref<Conversation[]>([])
  const currentConversationId = ref<string | null>(null)
  const messages = ref<ChatMessage[]>([])
  const streaming = ref(false)
  const models = ref<ModelConfig[]>([])
  const selectedModelId = ref('instruct')
  const workspaces = ref<Workspace[]>([])
  const currentWorkspace = ref<Workspace | null>(null)

  // ── Computed ──
  const selectedModel = computed(() =>
    models.value.find((m) => m.id === selectedModelId.value) ?? models.value[0]
  )

  let abortFn: (() => void) | null = null

  // ── Actions ──

  async function fetchModels() {
    try {
      const result = await api.getModels()
      console.log('[chatStore] fetchModels success:', result)
      models.value = result
    } catch (e) {
      console.error('[chatStore] fetchModels failed:', e)
      models.value = []
    }
  }

  // 后端就绪后自动重试加载（解决 onMounted 时端口未就绪的 race condition）
  // 使用 immediate: true 确保即使 status 已经是 'ready' 也能触发
  const appStore = useAppStore()
  let backendReadyRetried = false
  async function retryOnBackendReady() {
    console.log('[chatStore] retryOnBackendReady, status:', appStore.backendStatus, 'port:', appStore.backendPort, 'alreadyRetried:', backendReadyRetried)
    if (backendReadyRetried) return
    if (appStore.backendStatus !== 'ready') return
    backendReadyRetried = true
    if (models.value.length === 0) await fetchModels()
    if (conversations.value.length === 0) await fetchConversations()
    if (workspaces.value.length === 0) await fetchWorkspaces()
  }
  watch(() => appStore.backendStatus, retryOnBackendReady, { immediate: true })

  async function fetchConversations() {
    try {
      conversations.value = await api.listConversations()
    } catch {
      conversations.value = []
    }
  }

  async function createConversation(title?: string): Promise<Conversation> {
    // 自动从 currentWorkspace 关联 workspace_id：
    //   - currentWorkspace 不为空 → 工作目录对话
    //   - currentWorkspace 为空   → 普通对话 (workspace_id = null)
    const workspaceId = currentWorkspace.value?.id ?? null
    const conv = await api.createConversation(title, workspaceId)
    conversations.value.unshift(conv)
    return conv
  }

  async function switchConversation(id: string) {
    currentConversationId.value = id
    const conv = conversations.value.find((c) => c.id === id)
    if (conv?.workspace_id) {
      currentWorkspace.value = workspaces.value.find((w) => w.id === conv.workspace_id) ?? null
    } else {
      currentWorkspace.value = null
    }
    await loadMessages(id)
  }

  async function loadMessages(conversationId: string) {
    try {
      messages.value = await api.getMessages(conversationId)
    } catch {
      messages.value = []
    }
  }

  async function deleteConversation(id: string) {
    await api.deleteConversation(id)
    conversations.value = conversations.value.filter((c) => c.id !== id)
    if (currentConversationId.value === id) {
      currentConversationId.value = null
      messages.value = []
    }
  }

  async function updateConversationTitle(id: string, title: string) {
    const updated = await api.updateConversationTitle(id, title)
    const idx = conversations.value.findIndex((c) => c.id === id)
    if (idx !== -1) {
      conversations.value[idx] = { ...conversations.value[idx], ...updated }
    }
  }

  /** 发送消息 (完整的流式对话流程) */
  async function sendMessage(content: string, skillIds: string[] = []) {
    if (streaming.value || !content.trim()) return

    if (!appStore.backendPort) return

    // 获取技能上下文
    const skillStore = useSkillStore()
    const autoMatched = skillStore.matchSkills(content)
    const allSkillIds = [...new Set([...skillIds, ...autoMatched.map(s => s.id)])]
    const skillContext = skillStore.getSkillContext(allSkillIds)

    // 1. 如果没有当前会话，先创建
    if (!currentConversationId.value) {
      const title = content.slice(0, 30) + (content.length > 30 ? '...' : '')
      const conv = await createConversation(title)
      currentConversationId.value = conv.id
    }

    // 2. 添加用户消息到本地 (乐观更新)
    const userMsg: ChatMessage = {
      id: `temp-${Date.now()}`,
      conversation_id: currentConversationId.value!,
      role: 'user',
      content,
      tokens_used: 0,
      created_at: new Date().toISOString(),
    }
    messages.value.push(userMsg)

    // 3. 添加助手占位消息
    const assistantMsg: ChatMessage = {
      id: `temp-assistant-${Date.now()}`,
      conversation_id: currentConversationId.value!,
      role: 'assistant',
      content: '',
      streamingContent: '',
      streamingReasoning: '',
      tokens_used: 0,
      created_at: new Date().toISOString(),
    }
    messages.value.push(assistantMsg)

    // 4. 发起流式请求
    streaming.value = true
    const modelId = selectedModelId.value
    const enableThinking = selectedModel.value?.supports_thinking ?? false
    const streamStartTime = Date.now()

    // 快照：流式过程中用户可能切换会话，必须用固定引用避免写入错误会话
    const targetConvId = currentConversationId.value!
    const targetMsg = assistantMsg

    abortFn = streamChat({
      message: skillContext ? `${skillContext}\n\n${content}` : content,
      conversationId: targetConvId,
      modelId,
      enableThinking,
      onContent: (token) => {
        targetMsg.streamingContent = (targetMsg.streamingContent || '') + token
      },
      onReasoning: (token) => {
        targetMsg.streamingReasoning = (targetMsg.streamingReasoning || '') + token
      },
      onError: (err) => {
        streaming.value = false
        abortFn = null
        targetMsg.duration = Math.round(((Date.now() - streamStartTime) / 1000) * 10) / 10
        targetMsg.content = targetMsg.streamingContent || ''
        targetMsg.reasoning = targetMsg.streamingReasoning || undefined
        targetMsg.streamingContent = undefined
        targetMsg.streamingReasoning = undefined
        if (!targetMsg.content) {
          targetMsg.content = `错误: ${err}`
        }
      },
      onDone: async () => {
        streaming.value = false
        abortFn = null
        targetMsg.duration = Math.round(((Date.now() - streamStartTime) / 1000) * 10) / 10
        // 迁移 reasoning 作为兜底（loadMessages 失败时仍可显示）
        targetMsg.reasoning = targetMsg.streamingReasoning || undefined
        targetMsg.streamingContent = undefined
        targetMsg.streamingReasoning = undefined
        // 仅当用户仍在该会话时才重新加载，避免覆盖已切换到的会话
        if (currentConversationId.value === targetConvId) {
          // 先保留流式内容作为兜底，loadMessages 失败时不至于丢失
          const fallback = [...messages.value]
          try {
            await loadMessages(targetConvId)
          } catch {
            // 加载失败时保留现有消息（含流式内容），不清空
            messages.value = fallback
          }
        }
        fetchConversations()
      },
    })
  }

  /** 创建新会话并发送消息（用于定时任务调度器） */
  async function sendMessageToNewConversation(content: string, title?: string) {
    currentConversationId.value = null
    messages.value = []
    const convTitle = title || content.slice(0, 30) + (content.length > 30 ? '...' : '')
    const conv = await createConversation(convTitle)
    currentConversationId.value = conv.id
    await sendMessage(content)
  }

  function abortStream() {
    if (abortFn) {
      abortFn()
      abortFn = null
      streaming.value = false
      const last = messages.value[messages.value.length - 1]
      if (last && last.role === 'assistant') {
        last.content = last.streamingContent || '(已中止)'
        last.reasoning = last.streamingReasoning || undefined
        last.streamingContent = undefined
        last.streamingReasoning = undefined
      }
    }
  }

  // ── 工作区 Actions ──

  async function fetchWorkspaces() {
    try {
      workspaces.value = await api.listWorkspaces()
      currentWorkspace.value = workspaces.value.find(w => w.is_active) ?? null
    } catch {
      workspaces.value = []
      currentWorkspace.value = null
    }
  }

  async function selectWorkspace(id: string) {
    await api.activateWorkspace(id)
    // 重新拉取列表，让后端按 updated_at DESC 的"最近使用"排序生效
    // fetchWorkspaces 内部会同步更新 currentWorkspace
    await fetchWorkspaces()
  }

  async function replaceWorkspace(path: string, name?: string) {
    const ws = await api.replaceWorkspace(path, name)
    // 同步本地状态：所有项取消激活，再激活新返回的 ws
    // 后端可能复用现有 path（不创建新 id），需要按 id 查找更新而非 unshift
    const existingIdx = workspaces.value.findIndex(w => w.id === ws.id)
    if (existingIdx >= 0) {
      workspaces.value = workspaces.value.map(w => ({ ...w, is_active: 0 }))
      workspaces.value[existingIdx] = ws
    } else {
      workspaces.value = workspaces.value.map(w => ({ ...w, is_active: 0 }))
      workspaces.value.unshift(ws)
    }
    currentWorkspace.value = ws
    return ws
  }

  return {
    conversations,
    currentConversationId,
    messages,
    streaming,
    models,
    selectedModelId,
    selectedModel,
    workspaces,
    currentWorkspace,
    fetchModels,
    fetchConversations,
    createConversation,
    switchConversation,
    deleteConversation,
    updateConversationTitle,
    sendMessage,
    sendMessageToNewConversation,
    abortStream,
    fetchWorkspaces,
    selectWorkspace,
    replaceWorkspace,
  }
})

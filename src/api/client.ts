/**
 * HTTP 客户端封装 — 基于 backendPort 构建 API URL
 */
import { useAppStore } from '@/stores/app'

function getBaseUrl(): string {
  const appStore = useAppStore()
  const port = appStore.backendPort
  if (!port) throw new Error('Backend not ready')
  return `http://127.0.0.1:${port}/api`
}

async function request<T>(path: string, options?: RequestInit): Promise<T> {
  const url = `${getBaseUrl()}${path}`
  const { headers: customHeaders, ...restOptions } = options || {}
  const res = await fetch(url, {
    ...restOptions,
    headers: {
      ...(restOptions.method && restOptions.method !== 'GET' ? { 'Content-Type': 'application/json' } : {}),
      ...(customHeaders as Record<string, string>),
    },
  })
  if (!res.ok) {
    const err = await res.json().catch(() => ({ detail: res.statusText }))
    throw new Error(err.detail || res.statusText)
  }
  if (res.status === 204) return undefined as T
  return res.json()
}

// ── 会话 API ──

export interface Conversation {
  id: string
  title: string
  status: 'in_progress' | 'completed' | 'failed'
  workspace_id?: string
  created_at: string
  updated_at: string
  preview?: string
}

export interface Message {
  id: string
  conversation_id: string
  role: 'user' | 'assistant' | 'system'
  content: string
  reasoning?: string
  model_used?: string
  tokens_used: number
  created_at: string
}

export interface ModelConfig {
  id: string
  name: string
  full_id?: string
  provider?: string
  supports_thinking: boolean
}

export interface Workspace {
  id: string
  name: string
  path: string
  is_active: number
  created_at: string
  updated_at: string
}

export const api = {
  // 会话
  listConversations: (limit = 50, offset = 0) =>
    request<Conversation[]>(`/chat/conversations?limit=${limit}&offset=${offset}`),

  createConversation: (title?: string, workspaceId?: string | null) =>
    request<Conversation>('/chat/conversations', {
      method: 'POST',
      body: JSON.stringify({ title, workspace_id: workspaceId }),
    }),

  deleteConversation: (id: string) =>
    request<{ deleted: boolean }>(`/chat/conversations/${id}`, {
      method: 'DELETE',
    }),

  updateConversationTitle: (id: string, title: string) =>
    request<Conversation>(`/chat/conversations/${id}`, {
      method: 'PATCH',
      body: JSON.stringify({ title }),
    }),

  // 消息
  getMessages: (conversationId: string, limit = 50, offset = 0) =>
    request<Message[]>(`/chat/conversations/${conversationId}/messages?limit=${limit}&offset=${offset}`),

  // 模型
  getModels: () =>
    request<ModelConfig[]>('/models'),

  // 工作区
  listWorkspaces: () =>
    request<Workspace[]>('/workspaces'),

  getCurrentWorkspace: () =>
    request<Workspace | null>('/workspaces/current'),

  createWorkspace: (path: string, name?: string) =>
    request<Workspace>('/workspaces', {
      method: 'POST',
      body: JSON.stringify({ path, name }),
    }),

  activateWorkspace: (id: string) =>
    request<Workspace>(`/workspaces/${id}/activate`, {
      method: 'PATCH',
    }),

  deleteWorkspace: (id: string) =>
    request<{ ok: boolean }>(`/workspaces/${id}`, {
      method: 'DELETE',
    }),

  replaceWorkspace: (path: string, name?: string) =>
    request<Workspace>('/workspaces/replace', {
      method: 'POST',
      body: JSON.stringify({ path, name }),
    }),
}

// ── SSE 流式聊天 ──

export interface StreamChatOptions {
  message: string
  conversationId: string
  modelId: string
  enableThinking: boolean
  systemPrompt?: string
  onContent: (token: string) => void
  onReasoning: (token: string) => void
  onError: (error: string) => void
  onDone: () => void
}

export function streamChat(options: StreamChatOptions): () => void {
  const abortController = new AbortController()

  const run = async () => {
    try {
      const url = `${getBaseUrl()}/chat/stream`
      const res = await fetch(url, {
        method: 'POST',
        headers: { 'Content-Type': 'application/json' },
        body: JSON.stringify({
          message: options.message,
          conversation_id: options.conversationId,
          model_id: options.modelId,
          enable_thinking: options.enableThinking,
          system_prompt: options.systemPrompt,
        }),
        signal: abortController.signal,
      })

      if (!res.ok) {
        const err = await res.json().catch(() => ({ detail: res.statusText }))
        options.onError(err.detail || res.statusText)
        return
      }

      if (!res.body) {
        options.onError('Response body is empty')
        return
      }

      const reader = res.body.getReader()
      const decoder = new TextDecoder()
      let buffer = ''

      while (true) {
        const { done, value } = await reader.read()
        if (done) break

        buffer += decoder.decode(value, { stream: true })
        const lines = buffer.split('\n')
        buffer = lines.pop() || ''

        for (const line of lines) {
          if (line.startsWith('data: ')) {
            const data = line.slice(6)
            if (data === '[DONE]') {
              options.onDone()
              return
            }
            try {
              const parsed = JSON.parse(data)
              if (parsed.error) {
                options.onError(parsed.error)
                // 不 return，继续读取让后续 [DONE] 触发 onDone 完成状态机
              }
              if (parsed.content) options.onContent(parsed.content)
              if (parsed.reasoning) options.onReasoning(parsed.reasoning)
            } catch {
              // ignore parse errors for heartbeat etc.
            }
          }
        }
      }

      // stream ended without [DONE]
      options.onDone()
    } catch (e: unknown) {
      if (e instanceof Error && e.name !== 'AbortError') {
        options.onError(e.message)
      }
    }
  }

  run()
  return () => abortController.abort()
}

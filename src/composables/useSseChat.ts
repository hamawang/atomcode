/**
 * SSE 聊天 composable — 封装流式聊天逻辑
 */
import { ref } from 'vue'
import { streamChat } from '@/api/client'

export function useSseChat() {
  const streaming = ref(false)
  let abortFn: (() => void) | null = null

  function send(options: {
    message: string
    conversationId: string
    modelId: string
    enableThinking: boolean
    onContent: (token: string) => void
    onReasoning: (token: string) => void
    onError: (error: string) => void
    onDone: () => void
  }) {
    streaming.value = true

    abortFn = streamChat({
      ...options,
      onError: (err) => {
        streaming.value = false
        abortFn = null
        options.onError(err)
      },
      onDone: () => {
        streaming.value = false
        abortFn = null
        options.onDone()
      },
    })
  }

  function abort() {
    if (abortFn) {
      abortFn()
      abortFn = null
      streaming.value = false
    }
  }

  return { streaming, send, abort }
}

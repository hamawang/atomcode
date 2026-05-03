import { create } from 'zustand'
import { Message } from '../types'
import client from '../api/client'

interface MessageState {
  messages: Message[]
  isLoading: boolean
  error: string | null
  fetchMessages: (sessionId: string) => Promise<void>
  sendMessage: (sessionId: string, content: string) => Promise<void>
  clearMessages: () => void
}

export const useMessageStore = create<MessageState>((set) => ({
  messages: [],
  isLoading: false,
  error: null,

  fetchMessages: async (sessionId: string) => {
    set({ isLoading: true, error: null })
    try {
      const response = await client.get(`/sessions/${sessionId}/messages`)
      set({
        messages: response.data.data,
        isLoading: false,
      })
    } catch (error: any) {
      set({
        error: error.response?.data?.error || 'Failed to fetch messages',
        isLoading: false,
      })
    }
  },

  sendMessage: async (sessionId: string, content: string) => {
    try {
      const response = await client.post(`/sessions/${sessionId}/messages`, {
        content,
      })
      set((state) => ({
        messages: [...state.messages, response.data.data],
      }))
    } catch (error: any) {
      set({
        error: error.response?.data?.error || 'Failed to send message',
      })
    }
  },

  clearMessages: () => set({ messages: [] }),
}))

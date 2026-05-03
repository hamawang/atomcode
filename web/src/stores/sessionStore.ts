import { create } from 'zustand'
import { Session, CreateSessionRequest } from '../types'
import client from '../api/client'

interface SessionState {
  sessions: Session[]
  currentSession: Session | null
  isLoading: boolean
  error: string | null
  fetchSessions: () => Promise<void>
  createSession: (request: CreateSessionRequest) => Promise<void>
  selectSession: (sessionId: string) => void
  deleteSession: (sessionId: string) => Promise<void>
}

export const useSessionStore = create<SessionState>((set, get) => ({
  sessions: [],
  currentSession: null,
  isLoading: false,
  error: null,

  fetchSessions: async () => {
    set({ isLoading: true, error: null })
    try {
      const response = await client.get('/sessions')
      set({
        sessions: response.data.data,
        isLoading: false,
      })
    } catch (error: any) {
      set({
        error: error.response?.data?.error || 'Failed to fetch sessions',
        isLoading: false,
      })
    }
  },

  createSession: async (request: CreateSessionRequest) => {
    set({ isLoading: true, error: null })
    try {
      const response = await client.post('/sessions', request)
      const newSession = response.data.data
      set((state) => ({
        sessions: [...state.sessions, newSession],
        currentSession: newSession,
        isLoading: false,
      }))
    } catch (error: any) {
      set({
        error: error.response?.data?.error || 'Failed to create session',
        isLoading: false,
      })
    }
  },

  selectSession: (sessionId: string) => {
    const session = get().sessions.find((s) => s.id === sessionId)
    set({ currentSession: session || null })
  },

  deleteSession: async (sessionId: string) => {
    try {
      await client.delete(`/sessions/${sessionId}`)
      set((state) => ({
        sessions: state.sessions.filter((s) => s.id !== sessionId),
        currentSession:
          state.currentSession?.id === sessionId
            ? null
            : state.currentSession,
      }))
    } catch (error: any) {
      set({
        error: error.response?.data?.error || 'Failed to delete session',
      })
    }
  },
}))

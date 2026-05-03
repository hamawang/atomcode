import { useSessionStore } from '../stores/sessionStore'

export function useSession() {
  const {
    sessions,
    currentSession,
    isLoading,
    error,
    fetchSessions,
    createSession,
    selectSession,
    deleteSession,
  } = useSessionStore()

  return {
    sessions,
    currentSession,
    isLoading,
    error,
    fetchSessions,
    createSession,
    selectSession,
    deleteSession,
  }
}

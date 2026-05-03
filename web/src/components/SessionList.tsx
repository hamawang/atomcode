import React, { useEffect } from 'react'
import { useSession } from '../hooks/useSession'

export function SessionList() {
  const { sessions, currentSession, isLoading, fetchSessions, selectSession } =
    useSession()

  useEffect(() => {
    fetchSessions()
  }, [fetchSessions])

  if (isLoading) {
    return <div>Loading sessions...</div>
  }

  return (
    <div className="bg-white shadow rounded-lg p-4">
      <h2 className="text-lg font-semibold mb-4">Sessions</h2>
      <div className="space-y-2">
        {sessions.map((session) => (
          <div
            key={session.id}
            className={`p-3 rounded cursor-pointer ${
              currentSession?.id === session.id
                ? 'bg-blue-100 border-blue-300'
                : 'bg-gray-50 hover:bg-gray-100'
            }`}
            onClick={() => selectSession(session.id)}
          >
            <div className="font-medium">{session.name}</div>
            <div className="text-sm text-gray-500">{session.status}</div>
          </div>
        ))}
      </div>
    </div>
  )
}

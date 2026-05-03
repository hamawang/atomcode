import React, { useEffect, useRef } from 'react'
import { useMessageStore } from '../stores/messageStore'
import { useSession } from '../hooks/useSession'

export function ChatArea() {
  const { currentSession } = useSession()
  const { messages, isLoading, fetchMessages } = useMessageStore()
  const messagesEndRef = useRef<HTMLDivElement>(null)

  useEffect(() => {
    if (currentSession) {
      fetchMessages(currentSession.id)
    }
  }, [currentSession, fetchMessages])

  useEffect(() => {
    messagesEndRef.current?.scrollIntoView({ behavior: 'smooth' })
  }, [messages])

  if (!currentSession) {
    return (
      <div className="bg-white shadow rounded-lg p-4 h-96 flex items-center justify-center">
        <div className="text-gray-500">Select a session to start chatting</div>
      </div>
    )
  }

  return (
    <div className="bg-white shadow rounded-lg p-4 h-96 flex flex-col">
      <div className="flex-1 overflow-y-auto mb-4">
        {isLoading ? (
          <div>Loading messages...</div>
        ) : (
          messages.map((message) => (
            <div
              key={message.id}
              className={`mb-2 ${
                message.role === 'user' ? 'text-right' : 'text-left'
              }`}
            >
              <div
                className={`inline-block p-2 rounded ${
                  message.role === 'user'
                    ? 'bg-blue-500 text-white'
                    : 'bg-gray-200'
                }`}
              >
                {message.content}
              </div>
            </div>
          ))
        )}
        <div ref={messagesEndRef} />
      </div>
    </div>
  )
}

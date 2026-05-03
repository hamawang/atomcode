import React, { useState } from 'react'
import { useMessageStore } from '../stores/messageStore'
import { useSession } from '../hooks/useSession'

export function MessageInput() {
  const { currentSession } = useSession()
  const { sendMessage } = useMessageStore()
  const [content, setContent] = useState('')

  const handleSubmit = async (e: React.FormEvent) => {
    e.preventDefault()
    if (!currentSession || !content.trim()) return

    await sendMessage(currentSession.id, content)
    setContent('')
  }

  if (!currentSession) {
    return null
  }

  return (
    <form onSubmit={handleSubmit} className="mt-4">
      <div className="flex gap-2">
        <input
          type="text"
          value={content}
          onChange={(e) => setContent(e.target.value)}
          placeholder="Type your message..."
          className="flex-1 p-2 border rounded"
        />
        <button
          type="submit"
          disabled={!content.trim()}
          className="px-4 py-2 bg-blue-500 text-white rounded hover:bg-blue-600 disabled:opacity-50"
        >
          Send
        </button>
      </div>
    </form>
  )
}

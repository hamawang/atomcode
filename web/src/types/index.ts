export interface User {
  id: string
  username: string
  email?: string
  role: 'admin' | 'user' | 'viewer'
  created_at: string
  last_login?: string
  is_active: boolean
}

export interface Session {
  id: string
  name: string
  status: 'active' | 'paused' | 'disconnected' | 'closed'
  working_dir: string
  created_at: string
  last_activity: string
  connected_devices: Device[]
  message_count: number
}

export interface Device {
  id: string
  device_type: 'terminal' | 'web' | 'mobile'
  name: string
  user_agent?: string
  ip_address?: string
  connected_at: string
  last_seen: string
}

export interface Message {
  id: string
  session_id: string
  role: 'user' | 'assistant' | 'system'
  content: string
  timestamp: string
}

export interface LoginRequest {
  username: string
  password: string
}

export interface LoginResponse {
  success: boolean
  data: {
    access_token: string
    refresh_token: string
    expires_in: number
    user: User
  }
}

export interface CreateSessionRequest {
  name?: string
  working_dir?: string
  spawn_mode?: 'same-dir' | 'worktree' | 'session'
}

export interface ApiResponse<T> {
  success: boolean
  data: T
  error?: string
}

export interface WebSocketMessage {
  type: string
  payload: any
}

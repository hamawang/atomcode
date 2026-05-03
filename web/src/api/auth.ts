import client from './client'
import { LoginRequest, LoginResponse, ApiResponse } from '../types'

export const authApi = {
  login: async (request: LoginRequest): Promise<LoginResponse> => {
    const response = await client.post<LoginResponse>('/auth/login', request)
    return response.data
  },

  logout: async (): Promise<void> => {
    await client.post('/auth/logout')
    localStorage.removeItem('access_token')
    localStorage.removeItem('refresh_token')
  },

  refreshToken: async (refreshToken: string): Promise<LoginResponse> => {
    const response = await client.post<LoginResponse>('/auth/refresh', {
      refresh_token: refreshToken,
    })
    return response.data
  },
}

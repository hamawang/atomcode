import { defineStore } from 'pinia'
import { ref } from 'vue'

export type AppMode = 'work' | 'ide' | 'ssh'

export const useAppStore = defineStore('app', () => {
  const currentMode = ref<AppMode>('work')
  const backendStatus = ref<'starting' | 'ready' | 'error'>('starting')
  const backendPort = ref<number>(0)

  function setMode(mode: AppMode) {
    currentMode.value = mode
  }

  function setBackendStatus(status: 'starting' | 'ready' | 'error', port?: number) {
    backendStatus.value = status
    if (port) backendPort.value = port
  }

  // 监听后端状态
  if (typeof window !== 'undefined' && window.electronAPI) {
    window.electronAPI.onBackendStatus((data) => {
      console.log('[appStore] backend:status IPC received:', data)
      if (data.status === 'ready') {
        setBackendStatus('ready', data.port)
      } else if (data.status === 'error') {
        setBackendStatus('error')
      }
    })
  }

  return { currentMode, backendStatus, backendPort, setMode, setBackendStatus }
})

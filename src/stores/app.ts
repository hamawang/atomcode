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

    // 兜底：主动查询后端端口，防止 IPC 事件在监听器注册前已发出导致竞态
    window.electronAPI.getBackendPort?.().then((port: number) => {
      if (port && backendPort.value === 0) {
        console.log('[appStore] getBackendPort fallback:', port)
        backendPort.value = port
        if (backendStatus.value === 'starting') {
          setBackendStatus('ready', port)
        }
      }
    }).catch(() => {})
  }

  return { currentMode, backendStatus, backendPort, setMode, setBackendStatus }
})

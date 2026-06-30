/**
 * SSH Store — 管理 SSH 连接配置和终端会话
 */
import { defineStore } from 'pinia'
import { ref, computed } from 'vue'

export interface SSHConnection {
  id: string
  name: string
  host: string
  port: number
  username: string
  authType: 'password' | 'privateKey' | 'agent'
  password?: string
  privateKeyPath?: string
  passphrase?: string
}

export interface TerminalSession {
  id: string
  name: string
  type: 'local' | 'remote'
  shell: string           // 本地: shell名, 远程: username@host
  connectionId?: string   // 远程连接的 ID
}

const STORAGE_KEY = 'ckun-ssh-connections'

function loadConnections(): SSHConnection[] {
  try {
    const raw = localStorage.getItem(STORAGE_KEY)
    return raw ? JSON.parse(raw) : []
  } catch {
    return []
  }
}

function saveConnections(connections: SSHConnection[]): void {
  localStorage.setItem(STORAGE_KEY, JSON.stringify(connections))
}

export const useSSHStore = defineStore('ssh', () => {
  // ─── State ────────────────────────────────────
  const connections = ref<SSHConnection[]>(loadConnections())
  const sessions = ref<TerminalSession[]>([])
  const activeSessionId = ref('')
  const connecting = ref(false)

  // ─── Computed ─────────────────────────────────
  const localSessions = computed(() => sessions.value.filter(s => s.type === 'local'))
  const activeSession = computed(() => sessions.value.find(s => s.id === activeSessionId.value))

  // ─── 本地终端 ─────────────────────────────────

  /** 解析 shell 到实际可执行文件路径（Windows 下检测常见安装位置） */
  async function resolveShellPath(shell: string): Promise<string> {
    const api = window.electronAPI
    if (!api) throw new Error('Electron API not available')

    // 非 Windows 环境直接使用 shell 名
    const isWindows = navigator.userAgent.includes('Windows')
    if (!isWindows) return shell

    const systemRoot = 'C:\\Windows'
    const pf = 'C:\\Program Files'
    const pf86 = 'C:\\Program Files (x86)'

    // 优先通过主进程解析 PATH / 注册表
    const resolvedFromPath = shell === 'Git Bash'
      ? await api.fsResolveProgram('bash')
      : shell === 'PowerShell'
        ? (await api.fsResolveProgram('pwsh')) || (await api.fsResolveProgram('powershell'))
        : null

    const candidates: Record<string, string[]> = {
      CMD: [`${systemRoot}\\System32\\cmd.exe`, 'cmd.exe'],
      PowerShell: [
        ...(resolvedFromPath ? [resolvedFromPath] : []),
        `${pf}\\PowerShell\\7\\pwsh.exe`,
        `${pf}\\PowerShell\\7-preview\\pwsh.exe`,
        `${systemRoot}\\System32\\WindowsPowerShell\\v1.0\\powershell.exe`,
        'pwsh.exe',
        'powershell.exe',
      ],
      'Git Bash': [
        ...(resolvedFromPath ? [resolvedFromPath] : []),
        `${pf}\\Git\\bin\\bash.exe`,
        `${pf}\\Git\\usr\\bin\\bash.exe`,
        `${pf86}\\Git\\bin\\bash.exe`,
        `${pf86}\\Git\\usr\\bin\\bash.exe`,
        'bash.exe',
        'bash',
      ],
      WSL: [`${systemRoot}\\System32\\wsl.exe`, 'wsl.exe'],
    }

    const list = candidates[shell] || [shell]
    for (const path of list) {
      if (await api.fsExists(path)) return path
    }

    throw new Error(`未找到 ${shell}，请确认已安装并添加到系统 PATH`)
  }

  /** 获取 shell 启动参数（解决某些 shell 被 node-pty 启动后立即退出的问题） */
  function getShellArgs(shell: string): string[] {
    switch (shell) {
      case 'PowerShell':
        return ['-NoLogo', '-NoExit']
      case 'Git Bash':
        return ['--login', '-i']
      case 'CMD':
        // /K 执行后保留窗口；不传参时 CMD 默认就是交互式，保留空数组
        return []
      case 'WSL':
        return []
      default:
        return []
    }
  }

  async function createLocalTerminal(shell: string): Promise<string> {
    const api = window.electronAPI
    if (!api) throw new Error('Electron API not available')

    const shellPath = await resolveShellPath(shell)
    const args = getShellArgs(shell)
    const result = await api.ptyCreate({ shell: shellPath, args })

    sessions.value.push({
      id: result.id,
      name: `${shell} #${localSessions.value.length + 1}`,
      type: 'local',
      shell,
    })

    activeSessionId.value = result.id
    return result.id
  }

  // ─── 远程连接 ─────────────────────────────────
  async function connectRemote(connectionId: string, cols: number, rows: number): Promise<string> {
    const conn = connections.value.find(c => c.id === connectionId)
    if (!conn) throw new Error(`Connection ${connectionId} not found`)

    const api = window.electronAPI
    if (!api) throw new Error('Electron API not available')

    connecting.value = true
    try {
      const { id, name } = await api.sshConnect({
        ...conn,
        cols,
        rows,
      })

      sessions.value.push({
        id,
        name: name || `${conn.username}@${conn.host}`,
        type: 'remote',
        shell: `${conn.username}@${conn.host}`,
        connectionId: conn.id,
      })

      activeSessionId.value = id
      return id
    } finally {
      connecting.value = false
    }
  }

  // ─── 关闭会话 ─────────────────────────────────
  async function closeSession(id: string): Promise<void> {
    const session = sessions.value.find(s => s.id === id)
    if (!session) return

    const api = window.electronAPI
    if (api) {
      if (session.type === 'local') {
        await api.ptyDestroy(id)
      } else {
        await api.sshDisconnect(id)
      }
    }

    removeSession(id)
  }

  /** 从列表中移除（用于退出事件回调） */
  function removeSession(id: string) {
    const idx = sessions.value.findIndex(s => s.id === id)
    if (idx !== -1) {
      sessions.value.splice(idx, 1)
      if (activeSessionId.value === id) {
        activeSessionId.value = sessions.value.length > 0
          ? sessions.value[Math.min(idx, sessions.value.length - 1)].id
          : ''
      }
    }
  }

  function switchSession(id: string) {
    activeSessionId.value = id
  }

  // ─── 标签右键批量关闭 ──────────────────────
  async function handleTabContextAction(action: string, targetId: string): Promise<void> {
    const idx = sessions.value.findIndex(s => s.id === targetId)
    if (idx === -1 && action !== 'closeAll') return

    let toClose: string[] = []

    switch (action) {
      case 'closeCurrent':
        toClose = [targetId]
        break
      case 'closeLeft':
        toClose = sessions.value.slice(0, idx).map(s => s.id)
        break
      case 'closeRight':
        toClose = sessions.value.slice(idx + 1).map(s => s.id)
        break
      case 'closeAll':
        toClose = sessions.value.map(s => s.id)
        break
    }

    for (const id of toClose) {
      await closeSession(id)
    }

    // 关闭后如果还有剩余会话，确保 activeSessionId 有效
    if (sessions.value.length > 0 && !sessions.value.find(s => s.id === activeSessionId.value)) {
      activeSessionId.value = sessions.value[sessions.value.length - 1].id
    }
  }

  // ─── 连接管理 ─────────────────────────────────
  function addConnection(conn: Omit<SSHConnection, 'id'>): string {
    const id = `conn-${Date.now()}-${Math.random().toString(36).slice(2, 6)}`
    const newConn: SSHConnection = { ...conn, id }
    connections.value.push(newConn)
    saveConnections(connections.value)
    return id
  }

  function updateConnection(id: string, updates: Partial<Omit<SSHConnection, 'id'>>): void {
    const idx = connections.value.findIndex(c => c.id === id)
    if (idx !== -1) {
      connections.value[idx] = { ...connections.value[idx], ...updates }
      saveConnections(connections.value)
    }
  }

  function removeConnection(id: string): void {
    const idx = connections.value.findIndex(c => c.id === id)
    if (idx !== -1) {
      connections.value.splice(idx, 1)
      saveConnections(connections.value)
    }
  }

  return {
    connections,
    sessions,
    activeSessionId,
    activeSession,
    localSessions,
    connecting,
    createLocalTerminal,
    connectRemote,
    closeSession,
    removeSession,
    switchSession,
    handleTabContextAction,
    addConnection,
    updateConnection,
    removeConnection,
  }
})

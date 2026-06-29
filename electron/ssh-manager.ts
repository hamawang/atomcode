/**
 * SSH Manager — ssh2 远程连接管理
 * 在 Electron 主进程中运行，管理 SSH 连接和 Shell 通道
 */
import { Client, ClientChannel } from 'ssh2'
import { BrowserWindow } from 'electron'
import { readFileSync } from 'fs'

export interface SSHConnectionConfig {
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

interface SSHSession {
  id: string
  connectionId: string
  client: Client
  stream: ClientChannel | null
  name: string
}

export class SSHManager {
  private sessions = new Map<string, SSHSession>()
  private nextId = 1
  private mainWindow: BrowserWindow | null = null

  setWindow(win: BrowserWindow): void {
    this.mainWindow = win
  }

  /** 安全发送 IPC 消息（窗口已销毁时跳过） */
  private safeSend(channel: string, data: unknown): void {
    if (this.mainWindow && !this.mainWindow.isDestroyed()) {
      try { this.mainWindow.webContents.send(channel, data) } catch { /* EPIPE */ }
    }
  }

  /** 建立 SSH 连接并创建 Shell 通道 */
  async connect(config: SSHConnectionConfig, cols: number, rows: number): Promise<{ id: string; name: string }> {
    const id = `ssh-${this.nextId++}`
    const client = new Client()

    const connectConfig: any = {
      host: config.host,
      port: config.port,
      username: config.username,
      readyTimeout: 15000,
      keepaliveInterval: 10000,
      keepaliveCountMax: 3,
    }

    // 认证方式
    if (config.authType === 'password') {
      connectConfig.password = config.password
    } else if (config.authType === 'privateKey') {
      if (config.privateKeyPath) {
        connectConfig.privateKey = readFileSync(config.privateKeyPath, 'utf-8')
      }
      if (config.passphrase) {
        connectConfig.passphrase = config.passphrase
      }
    } else if (config.authType === 'agent') {
      connectConfig.agent = process.env.SSH_AUTH_SOCK || '\\\\.\\pipe\\openssh-ssh-agent'
    }

    return new Promise((resolve, reject) => {
      client.on('ready', () => {
        // 创建 Shell 通道
        client.shell({ term: 'xterm-256color', cols, rows }, (err, stream) => {
          if (err) {
            client.end()
            reject(new Error(`Shell channel failed: ${err.message}`))
            return
          }

          const name = config.name || `${config.username}@${config.host}`
          this.sessions.set(id, {
            id,
            connectionId: config.id,
            client,
            stream,
            name,
          })

          // Shell 数据 → 渲染进程
          stream.on('data', (data: Buffer) => {
            this.safeSend('ssh:data', { id, data: data.toString('utf-8') })
          })

          // Shell 关闭
          stream.on('close', () => {
            this.sessions.delete(id)
            this.safeSend('ssh:close', { id })
          })

          resolve({ id, name })
        })
      })

      client.on('error', (err) => {
        this.sessions.delete(id)
        reject(new Error(`SSH connection failed: ${err.message}`))
      })

      client.on('close', () => {
        if (this.sessions.has(id)) {
          this.sessions.delete(id)
          this.safeSend('ssh:close', { id })
        }
      })

      client.connect(connectConfig)
    })
  }

  /** 写入数据到 Shell */
  write(id: string, data: string): void {
    const session = this.sessions.get(id)
    if (session?.stream) {
      session.stream.write(data)
    }
  }

  /** 调整终端大小 */
  resize(id: string, cols: number, rows: number): void {
    const session = this.sessions.get(id)
    if (session?.stream) {
      try {
        session.stream.setWindow(rows, cols, 0, 0)
      } catch {
        // ignore resize errors
      }
    }
  }

  /** 断开连接 */
  disconnect(id: string): void {
    const session = this.sessions.get(id)
    if (session) {
      try {
        session.stream?.close()
      } catch {
        // ignore
      }
      try {
        session.client.end()
      } catch {
        // ignore
      }
      this.sessions.delete(id)
    }
  }

  /** 列出所有活跃会话 */
  list(): Array<{ id: string; connectionId: string; name: string }> {
    return Array.from(this.sessions.values()).map(({ id, connectionId, name }) => ({
      id,
      connectionId,
      name,
    }))
  }

  /** 清理所有会话 */
  disconnectAll(): void {
    for (const session of this.sessions.values()) {
      try {
        session.stream?.close()
      } catch {
        // ignore
      }
      try {
        session.client.end()
      } catch {
        // ignore
      }
    }
    this.sessions.clear()
  }
}

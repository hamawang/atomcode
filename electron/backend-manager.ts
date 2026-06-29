import { spawn, ChildProcess } from 'child_process'
import { join } from 'path'
import { app } from 'electron'
import http from 'http'

/**
 * Python FastAPI 后端进程管理器
 * 负责 spawn、健康检查、优雅关闭
 */
export class BackendManager {
  private process: ChildProcess | null = null
  private port: number = 0

  /**
   * 启动 Python 后端，返回就绪的端口号
   */
  async start(): Promise<number> {
    this.port = await this.findFreePort(8010, 8100)

    const backendDir = this.getBackendDir()
    const pythonCmd = this.getPythonCommand()

    console.log(`[BackendManager] Starting Python backend on port ${this.port}`)
    console.log(`[BackendManager] Backend dir: ${backendDir}`)
    console.log(`[BackendManager] Python cmd: ${pythonCmd}`)

    this.process = spawn(pythonCmd, ['main.py', '--port', String(this.port)], {
      cwd: backendDir,
      env: { ...process.env, PYTHONUNBUFFERED: '1' },
      stdio: ['ignore', 'pipe', 'pipe']
    })

    this.process.stdout?.on('data', (data: Buffer) => {
      try { console.log(`[Python] ${data.toString().trim()}`) } catch { /* EPIPE on exit */ }
    })

    this.process.stderr?.on('data', (data: Buffer) => {
      try { console.error(`[Python] ${data.toString().trim()}`) } catch { /* EPIPE on exit */ }
    })

    this.process.on('exit', (code) => {
      console.log(`[BackendManager] Python process exited with code ${code}`)
      this.process = null
    })

    // 等待后端就绪
    await this.waitForReady(this.port, 15000)
    return this.port
  }

  /**
   * 停止 Python 后端
   */
  stop(): void {
    if (!this.process) return
    console.log('[BackendManager] Stopping Python backend...')

    // 优雅关闭
    this.process.kill('SIGTERM')

    // 超时强杀
    const forceKillTimer = setTimeout(() => {
      if (this.process) {
        console.log('[BackendManager] Force killing Python process')
        this.process.kill('SIGKILL')
      }
    }, 5000)

    this.process.once('exit', () => {
      clearTimeout(forceKillTimer)
      this.process = null
    })
  }

  getPort(): number {
    return this.port
  }

  /**
   * 获取 backend 目录路径
   * 开发模式：项目根目录/backend
   * 生产模式：app 资源目录/backend
   */
  private getBackendDir(): string {
    if (app.isPackaged) {
      return join(process.resourcesPath, 'backend')
    }
    return join(app.getAppPath(), 'backend')
  }

  /**
   * 获取 Python 命令
   * 优先使用系统 Python，后续可改为嵌入式 Python
   */
  private getPythonCommand(): string {
    return process.platform === 'win32' ? 'python' : 'python3'
  }

  /**
   * 查找可用端口
   */
  private findFreePort(start: number, end: number): Promise<number> {
    return new Promise((resolve, reject) => {
      const tryPort = (port: number) => {
        if (port > end) {
          reject(new Error(`No free port found in range ${start}-${end}`))
          return
        }
        const server = http.createServer()
        server.once('error', () => tryPort(port + 1))
        server.once('listening', () => {
          server.close(() => resolve(port))
        })
        server.listen(port, '127.0.0.1')
      }
      tryPort(start)
    })
  }

  /**
   * 轮询健康检查端点直到后端就绪
   */
  private waitForReady(port: number, timeoutMs: number): Promise<void> {
    return new Promise((resolve, reject) => {
      const start = Date.now()
      const check = () => {
        if (Date.now() - start > timeoutMs) {
          reject(new Error(`Backend did not become ready within ${timeoutMs}ms`))
          return
        }

        const req = http.get(`http://127.0.0.1:${port}/api/health`, (res) => {
          if (res.statusCode === 200) {
            res.resume()
            resolve()
          } else {
            res.resume()
            setTimeout(check, 500)
          }
        })

        req.on('error', () => {
          setTimeout(check, 500)
        })

        req.setTimeout(2000, () => {
          req.destroy()
          setTimeout(check, 500)
        })
      }

      check()
    })
  }
}

import { app, BrowserWindow, ipcMain, shell, dialog } from 'electron'
import { join, normalize } from 'path'
import { is } from '@electron-toolkit/utils'
import { readdir, readFile, writeFile, stat, mkdir, rename, rm } from 'fs/promises'
import { existsSync } from 'fs'
import { homedir } from 'os'
import { execSync } from 'child_process'
import { BackendManager } from './backend-manager'
import { PtyManager } from './pty-manager'
import { SSHManager } from './ssh-manager'

let mainWindow: BrowserWindow | null = null
let backendManager: BackendManager | null = null
let ptyManager: PtyManager | null = null
let sshManager: SSHManager | null = null

function createWindow(): void {
  mainWindow = new BrowserWindow({
    width: 1280,
    height: 800,
    minWidth: 960,
    minHeight: 600,
    show: false,
    frame: false,
    titleBarStyle: 'hidden',
    backgroundColor: '#0d1117',
    webPreferences: {
      preload: join(__dirname, '../preload/index.js'),
      sandbox: false,
      contextIsolation: true,
      nodeIntegration: false
    }
  })

  mainWindow.on('ready-to-show', () => {
    mainWindow?.show()
  })

  mainWindow.webContents.setWindowOpenHandler((details) => {
    shell.openExternal(details.url)
    return { action: 'deny' }
  })

  if (is.dev && process.env['ELECTRON_RENDERER_URL']) {
    mainWindow.loadURL(process.env['ELECTRON_RENDERER_URL'])
  } else {
    mainWindow.loadFile(join(__dirname, '../renderer/index.html'))
  }
}

// ─── Window Control IPC ────────────────────────────
function setupWindowIPC(): void {
  ipcMain.handle('win:minimize', () => mainWindow?.minimize())
  ipcMain.handle('win:maximize', () => {
    if (mainWindow?.isMaximized()) {
      mainWindow.unmaximize()
    } else {
      mainWindow?.maximize()
    }
  })
  ipcMain.handle('win:close', () => mainWindow?.close())
  ipcMain.handle('win:isMaximized', () => mainWindow?.isMaximized() ?? false)
}

// ─── File System IPC ────────────────────────────────

/** 在 PATH 环境变量中查找可执行文件 */
function findProgramInPath(name: string): string | null {
  const isWindows = process.platform === 'win32'
  const paths = (process.env.PATH || '').split(isWindows ? ';' : ':')
  const exts = isWindows ? (process.env.PATHEXT || '.EXE;.CMD;.BAT;.COM').split(';') : ['']
  for (const dir of paths) {
    if (!dir) continue
    for (const ext of exts) {
      const full = join(dir, name + ext)
      if (existsSync(full)) return full
    }
  }
  return null
}

/** 读取 Git for Windows 安装路径（优先 HKLM， fallback HKCU） */
function findGitBashFromRegistry(): string | null {
  if (process.platform !== 'win32') return null
  const queries = [
    'reg query "HKLM\\SOFTWARE\\GitForWindows" /v InstallPath',
    'reg query "HKCU\\SOFTWARE\\GitForWindows" /v InstallPath',
  ]
  for (const query of queries) {
    try {
      const output = execSync(query, { encoding: 'utf-8', stdio: ['pipe', 'pipe', 'ignore'] })
      const match = output.match(/InstallPath\s+REG_SZ\s+(.+)/)
      if (match) {
        const installPath = match[1].trim()
        const bashPath = join(installPath, 'bin', 'bash.exe')
        if (existsSync(bashPath)) return bashPath
      }
    } catch {
      // ignore registry errors
    }
  }
  return null
}

function setupFSIPC(): void {
  // 读取目录内容
  ipcMain.handle('fs:readDir', async (_event, dirPath: string) => {
    try {
      const entries = await readdir(dirPath, { withFileTypes: true })
      const items = await Promise.all(
        entries.map(async (entry) => {
          const fullPath = join(dirPath, entry.name)
          try {
            const s = await stat(fullPath)
            return {
              name: entry.name,
              path: fullPath,
              isDirectory: entry.isDirectory(),
              size: s.size,
              modified: s.mtimeMs,
            }
          } catch {
            return {
              name: entry.name,
              path: fullPath,
              isDirectory: entry.isDirectory(),
              size: 0,
              modified: 0,
            }
          }
        })
      )
      // 排序: 文件夹在前，然后按名称
      items.sort((a, b) => {
        if (a.isDirectory !== b.isDirectory) return a.isDirectory ? -1 : 1
        return a.name.localeCompare(b.name)
      })
      return items
    } catch (err: any) {
      throw new Error(`Failed to read directory: ${err.message}`)
    }
  })

  // 读取文件内容
  ipcMain.handle('fs:readFile', async (_event, filePath: string) => {
    try {
      const content = await readFile(filePath, 'utf-8')
      return content
    } catch (err: any) {
      throw new Error(`Failed to read file: ${err.message}`)
    }
  })

  // 写入文件内容
  ipcMain.handle('fs:writeFile', async (_event, filePath: string, content: string) => {
    try {
      await writeFile(filePath, content, 'utf-8')
    } catch (err: any) {
      throw new Error(`Failed to write file: ${err.message}`)
    }
  })

  // 选择文件夹
  ipcMain.handle('fs:selectFolder', async () => {
    const result = await dialog.showOpenDialog(mainWindow!, {
      properties: ['openDirectory'],
    })
    if (result.canceled) return null
    return result.filePaths[0]
  })

  // 获取用户主目录
  ipcMain.handle('fs:getHomePath', () => homedir())

  // 创建目录
  ipcMain.handle('fs:mkdir', async (_event, dirPath: string) => {
    await mkdir(dirPath, { recursive: true })
  })

  // 重命名
  ipcMain.handle('fs:rename', async (_event, oldPath: string, newPath: string) => {
    await rename(oldPath, newPath)
  })

  // 移到回收站
  ipcMain.handle('fs:trash', async (_event, filePath: string) => {
    await shell.trashItem(filePath)
  })

  // 写入二进制文件（用于技能包资源文件解压）
  // data 为 base64 编码的字节数据，避免 IPC 序列化丢失字节
  ipcMain.handle('fs:writeBinaryFile', async (_event, filePath: string, data: string) => {
    try {
      const buf = Buffer.from(data, 'base64')
      await writeFile(filePath, buf)
    } catch (err: any) {
      throw new Error(`Failed to write binary file: ${err.message}`)
    }
  })

  // 路径拼接（主进程使用 Node path，避免渲染进程引入 polyfill）
  ipcMain.handle('fs:pathJoin', async (_event, ...segments: string[]) => {
    return join(...segments)
  })

  // 技能目录根路径：{userData}/skills
  ipcMain.handle('fs:getSkillsDir', async () => {
    const dir = join(app.getPath('userData'), 'skills')
    await mkdir(dir, { recursive: true })
    return dir
  })

  // 递归删除目录（用于卸载技能时清理资源）
  ipcMain.handle('fs:rmRF', async (_event, targetPath: string) => {
    try {
      // 安全：只允许删除技能目录下的路径，避免误删
      const skillsRoot = join(app.getPath('userData'), 'skills')
      const resolved = normalize(targetPath)
      if (!resolved.startsWith(normalize(skillsRoot))) {
        throw new Error('只允许删除技能目录下的文件')
      }
      await rm(resolved, { recursive: true, force: true })
    } catch (err: any) {
      throw new Error(`Failed to remove: ${err.message}`)
    }
  })

  // 列出目录下所有文件（递归），返回相对路径列表，用于导出时收集资源文件
  ipcMain.handle('fs:listFilesRecursive', async (_event, dirPath: string): Promise<string[]> => {
    try {
      const result: string[] = []
      async function walk(dir: string, base: string): Promise<void> {
        const entries = await readdir(dir, { withFileTypes: true })
        for (const entry of entries) {
          const fullPath = join(dir, entry.name)
          const relPath = join(base, entry.name)
          if (entry.isDirectory()) {
            await walk(fullPath, relPath)
          } else {
            result.push(relPath)
          }
        }
      }
      await walk(dirPath, '')
      return result
    } catch (err: any) {
      throw new Error(`Failed to list files: ${err.message}`)
    }
  })

  // 检查文件是否存在
  ipcMain.handle('fs:exists', (_event, filePath: string) => existsSync(filePath))

  // 按环境变量 PATH 查找可执行文件；对 bash 额外读取 Git for Windows 注册表
  ipcMain.handle('fs:resolveProgram', (_event, name: string) => {
    if (name === 'bash') {
      const gitBash = findGitBashFromRegistry()
      if (gitBash) return gitBash
    }
    return findProgramInPath(name)
  })
}

// ─── PTY IPC ────────────────────────────────────────
function setupPtyIPC(): void {
  ptyManager = new PtyManager()
  if (mainWindow) ptyManager.setWindow(mainWindow)

  ipcMain.handle('pty:create', (_event, opts?: { shell?: string; cwd?: string; cols?: number; rows?: number }) => {
    return ptyManager!.create(opts)
  })

  ipcMain.handle('pty:write', (_event, id: string, data: string) => {
    ptyManager!.write(id, data)
  })

  ipcMain.handle('pty:resize', (_event, id: string, cols: number, rows: number) => {
    ptyManager!.resize(id, cols, rows)
  })

  ipcMain.handle('pty:destroy', (_event, id: string) => {
    ptyManager!.destroy(id)
  })
}

// ─── SSH IPC ────────────────────────────────────────
function setupSSHIPC(): void {
  sshManager = new SSHManager()
  if (mainWindow) sshManager.setWindow(mainWindow)

  ipcMain.handle('ssh:connect', async (_event, config: any) => {
    const { cols, rows, ...connConfig } = config
    return sshManager!.connect(connConfig, cols || 80, rows || 24)
  })

  ipcMain.handle('ssh:write', (_event, id: string, data: string) => {
    sshManager!.write(id, data)
  })

  ipcMain.handle('ssh:resize', (_event, id: string, cols: number, rows: number) => {
    sshManager!.resize(id, cols, rows)
  })

  ipcMain.handle('ssh:disconnect', (_event, id: string) => {
    sshManager!.disconnect(id)
  })

  // 后端端口查询（渲染进程启动时兜底获取，防止 backend:status 事件丢失）
  ipcMain.handle('backend:getPort', () => {
    return backendManager?.getPort() ?? 0
  })
}

// ─── App Lifecycle ──────────────────────────────────
app.whenReady().then(async () => {
  setupWindowIPC()
  setupFSIPC()
  createWindow()
  setupPtyIPC()
  setupSSHIPC()

  // Start Python backend
  backendManager = new BackendManager()
  try {
    const port = await backendManager.start()
    console.log(`[BackendManager] Python backend ready on port ${port}`)
    if (mainWindow && !mainWindow.isDestroyed()) {
      mainWindow.webContents.send('backend:status', { status: 'ready', port })
    }
  } catch (err) {
    console.error('[BackendManager] Failed to start Python backend:', err)
    if (mainWindow && !mainWindow.isDestroyed()) {
      mainWindow.webContents.send('backend:status', { status: 'error', error: String(err) })
    }
  }

  app.on('activate', () => {
    if (BrowserWindow.getAllWindows().length === 0) createWindow()
  })
})

app.on('window-all-closed', () => {
  ptyManager?.destroyAll()
  sshManager?.disconnectAll()
  backendManager?.stop()
  if (process.platform !== 'darwin') {
    app.quit()
  }
})

app.on('before-quit', () => {
  ptyManager?.destroyAll()
  sshManager?.disconnectAll()
  backendManager?.stop()
})

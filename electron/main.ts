import { app, BrowserWindow, ipcMain, shell, dialog } from 'electron'
import { join } from 'path'
import { is } from '@electron-toolkit/utils'
import { readdir, readFile, writeFile, stat, mkdir, rename } from 'fs/promises'
import { homedir } from 'os'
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

  ipcMain.handle('pty:list', () => {
    return ptyManager!.list()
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

  ipcMain.handle('ssh:list', () => {
    return sshManager!.list()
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

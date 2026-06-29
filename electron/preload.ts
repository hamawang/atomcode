import { contextBridge, ipcRenderer } from 'electron'

/**
 * 安全暴露给渲染进程的 API
 * 渲染进程通过 window.electronAPI 调用
 */
contextBridge.exposeInMainWorld('electronAPI', {
  // 窗口控制
  windowMinimize: () => ipcRenderer.invoke('win:minimize'),
  windowMaximize: () => ipcRenderer.invoke('win:maximize'),
  windowClose: () => ipcRenderer.invoke('win:close'),
  windowIsMaximized: () => ipcRenderer.invoke('win:isMaximized'),

  // 后端状态监听
  onBackendStatus: (callback: (data: { status: string; port?: number; error?: string }) => void) => {
    const handler = (_event: any, data: any) => callback(data)
    ipcRenderer.on('backend:status', handler)
    return () => ipcRenderer.removeListener('backend:status', handler)
  },

  // 后端信息
  getBackendPort: () => ipcRenderer.invoke('backend:getPort'),

  // 文件系统
  fsReadDir: (dirPath: string) => ipcRenderer.invoke('fs:readDir', dirPath),
  fsReadFile: (filePath: string) => ipcRenderer.invoke('fs:readFile', filePath),
  fsWriteFile: (filePath: string, content: string) => ipcRenderer.invoke('fs:writeFile', filePath, content),
  fsSelectFolder: () => ipcRenderer.invoke('fs:selectFolder'),
  fsGetHomePath: () => ipcRenderer.invoke('fs:getHomePath'),
  fsMkdir: (dirPath: string) => ipcRenderer.invoke('fs:mkdir', dirPath),
  fsRename: (oldPath: string, newPath: string) => ipcRenderer.invoke('fs:rename', oldPath, newPath),
  fsTrash: (filePath: string) => ipcRenderer.invoke('fs:trash', filePath),
  fsWriteBinaryFile: (filePath: string, base64Data: string) => ipcRenderer.invoke('fs:writeBinaryFile', filePath, base64Data),
  fsPathJoin: (...segments: string[]) => ipcRenderer.invoke('fs:pathJoin', ...segments),
  fsGetSkillsDir: () => ipcRenderer.invoke('fs:getSkillsDir'),
  fsRmRF: (targetPath: string) => ipcRenderer.invoke('fs:rmRF', targetPath),
  fsListFilesRecursive: (dirPath: string) => ipcRenderer.invoke('fs:listFilesRecursive', dirPath),

  // PTY 终端
  ptyCreate: (opts?: { shell?: string; cwd?: string; cols?: number; rows?: number }) => ipcRenderer.invoke('pty:create', opts),
  ptyWrite: (id: string, data: string) => ipcRenderer.invoke('pty:write', id, data),
  ptyResize: (id: string, cols: number, rows: number) => ipcRenderer.invoke('pty:resize', id, cols, rows),
  ptyDestroy: (id: string) => ipcRenderer.invoke('pty:destroy', id),
  ptyList: () => ipcRenderer.invoke('pty:list'),
  onPtyData: (callback: (data: { id: string; data: string }) => void) => {
    const handler = (_event: any, data: any) => callback(data)
    ipcRenderer.on('pty:data', handler)
    return () => ipcRenderer.removeListener('pty:data', handler)
  },
  onPtyExit: (callback: (data: { id: string; exitCode: number }) => void) => {
    const handler = (_event: any, data: any) => callback(data)
    ipcRenderer.on('pty:exit', handler)
    return () => ipcRenderer.removeListener('pty:exit', handler)
  },

  // SSH 远程连接
  sshConnect: (config: any) => ipcRenderer.invoke('ssh:connect', config),
  sshWrite: (id: string, data: string) => ipcRenderer.invoke('ssh:write', id, data),
  sshResize: (id: string, cols: number, rows: number) => ipcRenderer.invoke('ssh:resize', id, cols, rows),
  sshDisconnect: (id: string) => ipcRenderer.invoke('ssh:disconnect', id),
  sshList: () => ipcRenderer.invoke('ssh:list'),
  onSshData: (callback: (data: { id: string; data: string }) => void) => {
    const handler = (_event: any, data: any) => callback(data)
    ipcRenderer.on('ssh:data', handler)
    return () => ipcRenderer.removeListener('ssh:data', handler)
  },
  onSshClose: (callback: (data: { id: string }) => void) => {
    const handler = (_event: any, data: any) => callback(data)
    ipcRenderer.on('ssh:close', handler)
    return () => ipcRenderer.removeListener('ssh:close', handler)
  },
})

/**
 * TypeScript 类型声明（同步到 src/env.d.ts）
 */
export interface ElectronAPI {
  windowMinimize: () => Promise<void>
  windowMaximize: () => Promise<void>
  windowClose: () => Promise<void>
  windowIsMaximized: () => Promise<boolean>
  onBackendStatus: (callback: (data: { status: string; port?: number; error?: string }) => void) => () => void
  getBackendPort: () => Promise<number>
  fsReadDir: (dirPath: string) => Promise<FileEntry[]>
  fsReadFile: (filePath: string) => Promise<string>
  fsWriteFile: (filePath: string, content: string) => Promise<void>
  fsSelectFolder: () => Promise<string | null>
  fsGetHomePath: () => Promise<string>
  fsMkdir: (dirPath: string) => Promise<void>
  fsRename: (oldPath: string, newPath: string) => Promise<void>
  fsTrash: (filePath: string) => Promise<void>
  fsWriteBinaryFile: (filePath: string, base64Data: string) => Promise<void>
  fsPathJoin: (...segments: string[]) => Promise<string>
  fsGetSkillsDir: () => Promise<string>
  fsRmRF: (targetPath: string) => Promise<void>
  fsListFilesRecursive: (dirPath: string) => Promise<string[]>
  ptyCreate: (opts?: { shell?: string; cwd?: string; cols?: number; rows?: number }) => Promise<{ id: string; shell: string }>
  ptyWrite: (id: string, data: string) => Promise<void>
  ptyResize: (id: string, cols: number, rows: number) => Promise<void>
  ptyDestroy: (id: string) => Promise<void>
  ptyList: () => Promise<Array<{ id: string; shell: string; cwd: string }>>
  onPtyData: (callback: (data: { id: string; data: string }) => void) => () => void
  onPtyExit: (callback: (data: { id: string; exitCode: number }) => void) => () => void
  sshConnect: (config: any) => Promise<{ id: string; name: string }>
  sshWrite: (id: string, data: string) => Promise<void>
  sshResize: (id: string, cols: number, rows: number) => Promise<void>
  sshDisconnect: (id: string) => Promise<void>
  sshList: () => Promise<Array<{ id: string; connectionId: string; name: string }>>
  onSshData: (callback: (data: { id: string; data: string }) => void) => () => void
  onSshClose: (callback: (data: { id: string }) => void) => () => void
}

export interface FileEntry {
  name: string
  path: string
  isDirectory: boolean
  size: number
  modified: number
}

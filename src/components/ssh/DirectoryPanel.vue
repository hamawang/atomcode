<template>
  <div class="dir-panel">
    <div class="dir-header">
      <div class="dir-path" title="当前路径">
        <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" width="14" height="14"><path d="M3 9l9-7 9 7v11a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2z"/><polyline points="9 22 9 12 15 12 15 22"/></svg>
        <span class="path-text">{{ rootPath }}</span>
      </div>
      <div class="dir-actions">
        <button class="icon-btn" title="选择目录" @click="selectFolder">
          <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2"><path d="M22 19a2 2 0 0 1-2 2H4a2 2 0 0 1-2-2V5a2 2 0 0 1 2-2h5l2 3h9a2 2 0 0 1 2 2z"/></svg>
        </button>
        <button class="icon-btn" title="刷新" @click="refresh">
          <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2"><polyline points="23 4 23 10 17 10"/><path d="M20.49 15a9 9 0 1 1-2.12-9.36L23 10"/></svg>
        </button>
      </div>
    </div>
    <div class="dir-tree" @contextmenu.prevent>
      <template v-if="tree.length > 0">
        <FileTreeNode
          v-for="item in tree"
          :key="item.path"
          :item="item"
          :depth="0"
          :expanded-dirs="expandedDirs"
          :children-cache="childrenCache"
          @toggle="toggleDir"
          @contextmenu="onContextMenu"
        />
      </template>
      <div v-else-if="loading" class="dir-loading">加载中...</div>
      <div v-else class="dir-empty">目录为空</div>
    </div>

    <!-- 右键菜单 -->
    <Teleport to="body">
      <div
        v-if="ctxMenu.visible"
        class="ctx-menu"
        :style="{ left: ctxMenu.x + 'px', top: ctxMenu.y + 'px' }"
        @click="ctxMenu.visible = false"
        @contextmenu.prevent
      >
        <div class="ctx-item" @click="handleCtxAction('newFolder')">
          <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" width="14" height="14"><path d="M22 19a2 2 0 0 1-2 2H4a2 2 0 0 1-2-2V5a2 2 0 0 1 2-2h5l2 3h9a2 2 0 0 1 2 2z"/><line x1="12" y1="11" x2="12" y2="17"/><line x1="9" y1="14" x2="15" y2="14"/></svg>
          新建文件夹
        </div>
        <template v-if="ctxMenu.item">
          <div class="ctx-sep"></div>
          <div class="ctx-item" @click="handleCtxAction('copyPath')">
            <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" width="14" height="14"><rect x="9" y="9" width="13" height="13" rx="2"/><path d="M5 15H4a2 2 0 0 1-2-2V4a2 2 0 0 1 2-2h9a2 2 0 0 1 2 2v1"/></svg>
            复制路径
          </div>
          <div class="ctx-item" @click="handleCtxAction('rename')">
            <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" width="14" height="14"><path d="M11 4H4a2 2 0 0 0-2 2v14a2 2 0 0 0 2 2h14a2 2 0 0 0 2-2v-7"/><path d="M18.5 2.5a2.121 2.121 0 0 1 3 3L12 15l-4 1 1-4 9.5-9.5z"/></svg>
            重命名
          </div>
          <div class="ctx-item danger" @click="handleCtxAction('delete')">
            <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" width="14" height="14"><polyline points="3 6 5 6 21 6"/><path d="M19 6v14a2 2 0 0 1-2 2H7a2 2 0 0 1-2-2V6m3 0V4a2 2 0 0 1 2-2h4a2 2 0 0 1 2 2v2"/></svg>
            删除
          </div>
        </template>
      </div>
    </Teleport>

    <!-- 重命名弹窗 -->
    <Teleport to="body">
      <div v-if="renameDialog.visible" class="dialog-overlay" @click.self="renameDialog.visible = false">
        <div class="dialog-box">
          <div class="dialog-title">{{ renameDialog.isNew ? '新建文件夹' : '重命名' }}</div>
          <input
            ref="renameInput"
            v-model="renameDialog.name"
            class="dialog-input"
            @keydown.enter="confirmRename"
            @keydown.escape="renameDialog.visible = false"
          />
          <div class="dialog-actions">
            <button class="dialog-btn cancel" @click="renameDialog.visible = false">取消</button>
            <button class="dialog-btn confirm" @click="confirmRename">确定</button>
          </div>
        </div>
      </div>
    </Teleport>
  </div>
</template>

<script setup lang="ts">
import { ref, reactive, onMounted, onUnmounted, nextTick, defineComponent, h } from 'vue'

interface FileEntry {
  name: string
  path: string
  isDirectory: boolean
  size: number
  modified: number
}

const api = window.electronAPI!

const rootPath = ref('')
const tree = ref<FileEntry[]>([])
const loading = ref(false)
const expandedDirs = reactive(new Set<string>())
const childrenCache = reactive(new Map<string, FileEntry[]>())

// ─── 右键菜单 ─────────────────────────────
const ctxMenu = reactive({
  visible: false,
  x: 0,
  y: 0,
  item: null as FileEntry | null,
  parentPath: '',
})

// ─── 重命名/新建弹窗 ─────────────────────
const renameDialog = reactive({
  visible: false,
  name: '',
  isNew: false,
  parentPath: '',
  oldPath: '',
})
const renameInput = ref<HTMLInputElement | null>(null)

// ─── 加载目录 ─────────────────────────────
async function loadDir(dirPath: string): Promise<FileEntry[]> {
  try {
    const entries = await api.fsReadDir(dirPath)
    return entries.sort((a: FileEntry, b: FileEntry) => {
      if (a.isDirectory !== b.isDirectory) return a.isDirectory ? -1 : 1
      return a.name.localeCompare(b.name)
    })
  } catch {
    return []
  }
}

async function init() {
  rootPath.value = await api.fsGetHomePath()
  loading.value = true
  tree.value = await loadDir(rootPath.value)
  loading.value = false
}

async function refresh() {
  // 刷新根目录
  loading.value = true
  tree.value = await loadDir(rootPath.value)
  loading.value = false
  // 刷新已展开的子目录
  for (const dir of expandedDirs) {
    const children = await loadDir(dir)
    childrenCache.set(dir, children)
  }
}

async function selectFolder() {
  const path = await api.fsSelectFolder()
  if (path) {
    rootPath.value = path
    expandedDirs.clear()
    childrenCache.clear()
    loading.value = true
    tree.value = await loadDir(path)
    loading.value = false
  }
}

async function toggleDir(item: FileEntry) {
  if (expandedDirs.has(item.path)) {
    expandedDirs.delete(item.path)
  } else {
    expandedDirs.add(item.path)
    if (!childrenCache.has(item.path)) {
      const children = await loadDir(item.path)
      childrenCache.set(item.path, children)
    }
  }
}

// ─── 右键菜单 ─────────────────────────────
function onContextMenu(e: MouseEvent, item: FileEntry | null, parentPath: string) {
  ctxMenu.item = item
  ctxMenu.parentPath = parentPath
  ctxMenu.x = e.clientX
  ctxMenu.y = e.clientY
  ctxMenu.visible = true
}

function handleCtxAction(action: string) {
  ctxMenu.visible = false
  if (action === 'newFolder') {
    renameDialog.isNew = true
    renameDialog.name = ''
    renameDialog.parentPath = ctxMenu.item?.path || ctxMenu.parentPath || rootPath.value
    renameDialog.oldPath = ''
    renameDialog.visible = true
    nextTick(() => renameInput.value?.focus())
  } else if (action === 'rename' && ctxMenu.item) {
    renameDialog.isNew = false
    renameDialog.name = ctxMenu.item.name
    renameDialog.parentPath = ctxMenu.parentPath || rootPath.value
    renameDialog.oldPath = ctxMenu.item.path
    renameDialog.visible = true
    nextTick(() => {
      renameInput.value?.focus()
      // 选中文件名（不含扩展名）
      const dot = ctxMenu.item!.name.lastIndexOf('.')
      renameInput.value?.setSelectionRange(0, dot > 0 ? dot : ctxMenu.item!.name.length)
    })
  } else if (action === 'delete' && ctxMenu.item) {
    doDelete(ctxMenu.item)
  } else if (action === 'copyPath' && ctxMenu.item) {
    navigator.clipboard.writeText(ctxMenu.item.path).catch(err => {
      console.error('Failed to copy path:', err)
    })
  }
}

async function confirmRename() {
  const name = renameDialog.name.trim()
  if (!name) return

  if (renameDialog.isNew) {
    // 新建文件夹
    const newPath = renameDialog.parentPath + '\\' + name
    try {
      await api.fsMkdir(newPath)
      await refreshCurrentDir(renameDialog.parentPath)
    } catch (err: any) {
      console.error('mkdir failed:', err)
    }
  } else {
    // 重命名
    const parentDir = renameDialog.oldPath.substring(0, renameDialog.oldPath.lastIndexOf('\\'))
    const newPath = parentDir + '\\' + name
    try {
      await api.fsRename(renameDialog.oldPath, newPath)
      await refreshCurrentDir(parentDir)
    } catch (err: any) {
      console.error('rename failed:', err)
    }
  }
  renameDialog.visible = false
}

async function doDelete(item: FileEntry) {
  try {
    await api.fsTrash(item.path)
    const parentDir = item.path.substring(0, item.path.lastIndexOf('\\'))
    await refreshCurrentDir(parentDir)
  } catch (err: any) {
    console.error('trash failed:', err)
  }
}

async function refreshCurrentDir(dirPath: string) {
  if (dirPath === rootPath.value) {
    tree.value = await loadDir(rootPath.value)
  } else {
    const children = await loadDir(dirPath)
    childrenCache.set(dirPath, children)
  }
}

// 点击空白关闭菜单
function closeCtxMenu() {
  ctxMenu.visible = false
}

// ─── FileTreeNode (递归渲染组件) ──────────
const FileTreeNode = defineComponent({
  name: 'FileTreeNode',
  props: {
    item: { type: Object as () => FileEntry, required: true },
    depth: { type: Number, required: true },
    expandedDirs: { type: Object as () => Set<string>, required: true },
    childrenCache: { type: Object as () => Map<string, FileEntry[]>, required: true },
  },
  emits: ['toggle', 'contextmenu'],
  setup(props, { emit }) {
    function handleClick() {
      if (props.item.isDirectory) {
        emit('toggle', props.item)
      }
    }
    function handleCtxMenu(e: MouseEvent) {
      e.preventDefault()
      const parentPath = props.item.path.substring(0, props.item.path.lastIndexOf('\\'))
      emit('contextmenu', e, props.item, parentPath)
    }

    return () => {
      const isDir = props.item.isDirectory
      const isExpanded = props.expandedDirs.has(props.item.path)
      const children = props.childrenCache.get(props.item.path) || []
      const indent = props.depth * 16

      const nodeEl = h(
        'div',
        {
          class: ['tree-node', { expanded: isExpanded }],
          style: { paddingLeft: indent + 'px' },
          onClick: handleClick,
          onContextmenu: handleCtxMenu,
        },
        [
          h('svg', {
            class: 'tree-arrow',
            style: { visibility: isDir ? 'visible' : 'hidden' },
            viewBox: '0 0 24 24',
            fill: 'none',
            stroke: 'currentColor',
            'stroke-width': '2',
            width: 12,
            height: 12,
            innerHTML: '<polyline points="9 18 15 12 9 6"/>',
          }),
          h('span', {
            class: ['node-icon', isDir ? 'folder' : extToClass(props.item.name)],
            innerHTML: isDir
              ? '<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" width="14" height="14"><path d="M22 19a2 2 0 0 1-2 2H4a2 2 0 0 1-2-2V5a2 2 0 0 1 2-2h5l2 3h9a2 2 0 0 1 2 2z"/></svg>'
              : '<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" width="14" height="14"><path d="M13 2H6a2 2 0 0 0-2 2v16a2 2 0 0 0 2 2h12a2 2 0 0 0 2-2V9z"/><polyline points="13 2 13 9 20 9"/></svg>',
          }),
          h('span', { class: 'node-name' }, props.item.name),
        ]
      )

      const childEls = isExpanded && children.length > 0
        ? children.map((child: FileEntry) =>
            h(FileTreeNode, {
              key: child.path,
              item: child,
              depth: props.depth + 1,
              expandedDirs: props.expandedDirs,
              childrenCache: props.childrenCache,
              onToggle: (item: FileEntry) => emit('toggle', item),
              onContextmenu: (e: MouseEvent, item: FileEntry, parent: string) => emit('contextmenu', e, item, parent),
            })
          )
        : []

      return h('div', {}, [nodeEl, ...childEls])
    }
  },
})

function extToClass(name: string): string {
  const ext = name.split('.').pop()?.toLowerCase() || ''
  const colorMap: Record<string, string> = {
    js: 'js', ts: 'ts', vue: 'vue', py: 'py', json: 'json',
    html: 'html', css: 'css', md: 'md', sh: 'sh',
  }
  return colorMap[ext] || 'default'
}

onMounted(() => {
  init()
  document.addEventListener('click', closeCtxMenu)
})

onUnmounted(() => {
  document.removeEventListener('click', closeCtxMenu)
})
</script>

<style scoped>
.dir-panel {
  display: flex;
  flex-direction: column;
  height: 100%;
  overflow: hidden;
}

.dir-header {
  height: 36px;
  display: flex;
  align-items: center;
  justify-content: space-between;
  padding: 0 8px;
  border-bottom: 1px solid var(--border-subtle);
  flex-shrink: 0;
}

.dir-path {
  display: flex;
  align-items: center;
  gap: 6px;
  color: var(--text-secondary);
  font-size: 11px;
  overflow: hidden;
}

.path-text {
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
  font-family: var(--font-mono);
}

.dir-actions {
  display: flex;
  gap: 2px;
}

.icon-btn {
  width: 24px;
  height: 24px;
  display: flex;
  align-items: center;
  justify-content: center;
  border: none;
  background: transparent;
  color: var(--text-tertiary);
  cursor: pointer;
  border-radius: var(--radius-sm);
  transition: all var(--transition-fast);
}

.icon-btn:hover {
  background: var(--bg-hover);
  color: var(--text-secondary);
}

.icon-btn svg {
  width: 14px;
  height: 14px;
}

.dir-tree {
  flex: 1;
  overflow-y: auto;
  padding: 4px 0;
}

.dir-loading,
.dir-empty {
  padding: 20px;
  text-align: center;
  font-size: 12px;
  color: var(--text-tertiary);
}

/* ─── Tree Node ─── */
:deep(.tree-node) {
  height: 28px;
  display: flex;
  align-items: center;
  gap: 4px;
  padding-right: 8px;
  cursor: pointer;
  color: var(--text-secondary);
  font-size: 12px;
  transition: background var(--transition-fast);
}

:deep(.tree-node:hover) {
  background: var(--bg-hover);
  color: var(--text-primary);
}

:deep(.tree-arrow) {
  width: 12px;
  height: 12px;
  flex-shrink: 0;
  transition: transform var(--transition-fast);
}

:deep(.tree-node.expanded > .tree-arrow) {
  transform: rotate(90deg);
}

:deep(.node-icon) {
  flex-shrink: 0;
  display: flex;
  align-items: center;
}

:deep(.node-icon.folder) {
  color: var(--accent-yellow);
}

:deep(.node-name) {
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}

/* ─── Context Menu ─── */
.ctx-menu {
  position: fixed;
  background: var(--bg-elevated);
  border: 1px solid var(--border-default);
  border-radius: var(--radius-md);
  box-shadow: var(--shadow-lg);
  padding: 4px;
  min-width: 160px;
  z-index: 1000;
}

.ctx-item {
  height: 30px;
  display: flex;
  align-items: center;
  gap: 8px;
  padding: 0 10px;
  border-radius: var(--radius-sm);
  cursor: pointer;
  font-size: 12px;
  color: var(--text-secondary);
  transition: all var(--transition-fast);
}

.ctx-item:hover {
  background: var(--bg-hover);
  color: var(--text-primary);
}

.ctx-item.danger:hover {
  background: rgba(248, 81, 73, 0.1);
  color: var(--accent-red);
}

.ctx-sep {
  height: 1px;
  margin: 4px 8px;
  background: var(--border-subtle);
}

/* ─── Dialog ─── */
.dialog-overlay {
  position: fixed;
  inset: 0;
  background: rgba(0, 0, 0, 0.5);
  display: flex;
  align-items: center;
  justify-content: center;
  z-index: 1000;
}

.dialog-box {
  background: var(--bg-elevated);
  border: 1px solid var(--border-default);
  border-radius: var(--radius-lg);
  padding: 20px;
  width: 320px;
  box-shadow: var(--shadow-lg);
}

.dialog-title {
  font-size: 14px;
  font-weight: 600;
  color: var(--text-primary);
  margin-bottom: 12px;
}

.dialog-input {
  width: 100%;
  height: 34px;
  padding: 0 10px;
  border: 1px solid var(--border-default);
  border-radius: var(--radius-md);
  background: var(--bg-base);
  color: var(--text-primary);
  font-size: 13px;
  outline: none;
  font-family: var(--font-sans);
}

.dialog-input:focus {
  border-color: var(--accent-blue);
}

.dialog-actions {
  display: flex;
  justify-content: flex-end;
  gap: 8px;
  margin-top: 16px;
}

.dialog-btn {
  height: 30px;
  padding: 0 14px;
  border: 1px solid var(--border-default);
  border-radius: var(--radius-md);
  font-size: 12px;
  cursor: pointer;
  font-family: var(--font-sans);
  transition: all var(--transition-fast);
}

.dialog-btn.cancel {
  background: transparent;
  color: var(--text-secondary);
}

.dialog-btn.cancel:hover {
  background: var(--bg-hover);
}

.dialog-btn.confirm {
  background: var(--accent-blue);
  color: #fff;
  border-color: var(--accent-blue);
}

.dialog-btn.confirm:hover {
  opacity: 0.9;
}
</style>

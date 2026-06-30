<template>
  <div class="file-explorer">
    <div class="explorer-header">
      <h3>资源管理器</h3>
      <div class="header-actions">
        <button class="icon-btn" title="AI 助手" :class="{ active: ideStore.showAiPanel }" @click="ideStore.toggleAiPanel">
          <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.6" stroke-linecap="round" stroke-linejoin="round">
            <path d="M12 2l1.9 5.6L19.5 9.5l-5.6 1.9L12 17l-1.9-5.6L4.5 9.5l5.6-1.9z"/>
            <path d="M19 14l.7 2.1L22 17l-2.3.9L19 20l-.7-2.1L16 17l2.3-.9z"/>
          </svg>
        </button>
        <button class="icon-btn" title="打开文件夹" @click="selectFolder">
          <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2"><path d="M22 19a2 2 0 0 1-2 2H4a2 2 0 0 1-2-2V5a2 2 0 0 1 2-2h5l2 3h9a2 2 0 0 1 2 2z"/></svg>
        </button>
      </div>
    </div>

    <!-- 根目录名 -->
    <div v-if="rootPath" class="root-label" @click="toggleRoot">
      <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" :class="{ expanded: rootExpanded }"><polyline points="9 18 15 12 9 6"/></svg>
      <span>{{ rootName }}</span>
    </div>

    <!-- 文件树 -->
    <div v-if="rootExpanded && rootPath" class="tree-body">
      <TreeNode
        v-for="item in rootChildren"
        :key="item.path"
        :entry="item"
        :depth="0"
        :expanded-dirs="expandedDirs"
        :children-cache="childrenCache"
        :active-path="activePath"
        @toggle="toggleDir"
        @select="selectFile"
        @contextmenu="showFileContextMenu"
      />
    </div>

    <!-- 文件右键菜单 -->
    <div
      v-if="fileContextMenu.visible"
      class="file-context-menu"
      :style="{ left: fileContextMenu.x + 'px', top: fileContextMenu.y + 'px' }"
      @click.stop
    >
      <div class="context-menu-item" @click="handleFileAction('add-to-ai')">
        <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" width="14" height="14"><path d="M21 15a2 2 0 0 1-2 2H7l-4 4V5a2 2 0 0 1 2-2h14a2 2 0 0 1 2 2z"/></svg>
        加入 AI 对话
      </div>
      <div class="context-menu-item" @click="handleFileAction('copy-path')">
        <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" width="14" height="14"><rect x="9" y="9" width="13" height="13" rx="2" ry="2"/><path d="M5 15H4a2 2 0 0 1-2-2V4a2 2 0 0 1 2-2h9a2 2 0 0 1 2 2v1"/></svg>
        复制路径
      </div>
    </div>
  </div>
</template>

<script setup lang="ts">
import { ref, reactive, computed, h, defineComponent, onMounted, onUnmounted } from 'vue'
import { useIdeStore } from '@/stores/ide'

const ideStore = useIdeStore()

const emit = defineEmits<{
  'file-select': [path: string, name: string]
}>()

const rootPath = ref('')
const rootChildren = ref<FileEntry[]>([])
const rootExpanded = ref(true)
const expandedDirs = reactive(new Set<string>())
const childrenCache = reactive(new Map<string, FileEntry[]>())
const activePath = ref('')

// ── 文件右键菜单状态 ──
const fileContextMenu = ref({
  visible: false,
  x: 0,
  y: 0,
  targetEntry: null as FileEntry | null,
})

// 需要隐藏的目录/文件
const IGNORE_PATTERNS = [
  'node_modules', '.git', '.svn', '.hg', 'CVS',
  '.DS_Store', 'Thumbs.db', '.idea', '.vscode',
  'dist', 'build', '.next', '.nuxt', '.cache',
  '__pycache__', '.pytest_cache', '.mypy_cache',
  '*.pyc', '*.pyo', '*.class', '*.o', '*.so', '*.dll',
]

function shouldIgnore(name: string): boolean {
  return IGNORE_PATTERNS.some(pattern => {
    if (pattern.startsWith('*')) {
      return name.endsWith(pattern.slice(1))
    }
    return name === pattern
  })
}

const rootName = computed(() => {
  if (!rootPath.value) return ''
  const parts = rootPath.value.replace(/\\/g, '/').split('/')
  return parts[parts.length - 1] || rootPath.value
})

async function selectFolder() {
  const api = window.electronAPI
  if (!api) return
  const dir = await api.fsSelectFolder()
  if (!dir) return
  await loadFolder(dir)
}

async function loadFolder(dir: string) {
  rootPath.value = dir
  rootExpanded.value = true
  expandedDirs.clear()
  childrenCache.clear()
  rootChildren.value = await loadChildren(dir)
  ideStore.setLastFolderPath(dir)
}

async function loadChildren(dirPath: string): Promise<FileEntry[]> {
  const api = window.electronAPI
  if (!api) return []
  try {
    const items = await api.fsReadDir(dirPath)
    const filtered = items.filter(item => !shouldIgnore(item.name))
    childrenCache.set(dirPath, filtered)
    return filtered
  } catch {
    return []
  }
}

async function toggleDir(entry: FileEntry) {
  if (expandedDirs.has(entry.path)) {
    expandedDirs.delete(entry.path)
  } else {
    expandedDirs.add(entry.path)
    if (!childrenCache.has(entry.path)) {
      await loadChildren(entry.path)
    }
  }
}

function selectFile(entry: FileEntry) {
  activePath.value = entry.path
  emit('file-select', entry.path, entry.name)
}

function toggleRoot() {
  rootExpanded.value = !rootExpanded.value
}

// ── 文件右键菜单 ──

function showFileContextMenu(entry: FileEntry, e: MouseEvent) {
  fileContextMenu.value = {
    visible: true,
    x: e.clientX,
    y: e.clientY,
    targetEntry: entry,
  }
}

function hideFileContextMenu() {
  fileContextMenu.value.visible = false
  fileContextMenu.value.targetEntry = null
}

async function handleFileAction(action: string) {
  const target = fileContextMenu.value.targetEntry
  if (!target) return

  switch (action) {
    case 'add-to-ai': {
      if (target.isDirectory) {
        // 文件夹：发送文件夹路径作为上下文提示
        window.dispatchEvent(new CustomEvent('ide:add-file-context', {
          detail: {
            filePath: target.path,
            fileName: target.name,
            language: '',
            content: `[文件夹] ${target.path}`,
            isDirectory: true,
          },
        }))
      } else {
        // 文件：读取内容后发送
        const api = window.electronAPI
        if (!api) break
        try {
          const content = await api.fsReadFile(target.path)
          const ext = target.name.split('.').pop()?.toLowerCase() || ''
          window.dispatchEvent(new CustomEvent('ide:add-file-context', {
            detail: {
              filePath: target.path,
              fileName: target.name,
              language: ext,
              content,
              isDirectory: false,
            },
          }))
        } catch (err) {
          console.error('Failed to read file for AI context:', err)
        }
      }
      break
    }
    case 'copy-path': {
      navigator.clipboard.writeText(target.path).catch(() => {})
      break
    }
  }

  hideFileContextMenu()
}

function handleClickOutside() {
  if (fileContextMenu.value.visible) {
    hideFileContextMenu()
  }
}

// 暴露方法供 IdeView 调用
defineExpose({ openFolder: selectFolder })

// 生命周期
onMounted(() => {
  window.addEventListener('click', handleClickOutside)

  // 自动恢复上次打开的文件夹
  const lastPath = ideStore.lastFolderPath
  if (lastPath) {
    loadFolder(lastPath).catch((err) => {
      console.error('[FileExplorer] 恢复上次文件夹失败:', err)
      ideStore.setLastFolderPath(null)
    })
  }
})

onUnmounted(() => {
  window.removeEventListener('click', handleClickOutside)
})

// TreeNode 递归组件
const TreeNode = defineComponent({
  name: 'TreeNode',
  props: {
    entry: { type: Object as () => FileEntry, required: true },
    depth: { type: Number, default: 0 },
    expandedDirs: { type: Object as () => Set<string>, required: true },
    childrenCache: { type: Object as () => Map<string, FileEntry[]>, required: true },
    activePath: { type: String, default: '' },
  },
  emits: ['toggle', 'select', 'contextmenu'],
  setup(props, { emit }) {
    const isExpanded = computed(() => props.expandedDirs.has(props.entry.path))
    const children = computed(() => props.childrenCache.get(props.entry.path) || [])

    function handleClick() {
      if (props.entry.isDirectory) {
        emit('toggle', props.entry)
      } else {
        emit('select', props.entry)
      }
    }

    function handleContextmenu(e: MouseEvent) {
      e.preventDefault()
      e.stopPropagation()
      emit('contextmenu', props.entry, e)
    }

    const fileIcon = (entry: FileEntry) => {
      if (entry.isDirectory) {
        return h('svg', { viewBox: '0 0 24 24', fill: 'none', stroke: 'var(--accent-blue)', 'stroke-width': '2', class: 'tree-icon' }, [
          h('path', { d: 'M22 19a2 2 0 0 1-2 2H4a2 2 0 0 1-2-2V5a2 2 0 0 1 2-2h5l2 3h9a2 2 0 0 1 2 2z' }),
        ])
      }
      // 根据扩展名选颜色
      const ext = entry.name.split('.').pop()?.toLowerCase() || ''
      const colorMap: Record<string, string> = {
        ts: 'var(--accent-blue)', js: 'var(--accent-orange)', vue: 'var(--accent-green)',
        py: 'var(--accent-green)', json: 'var(--accent-orange)', md: 'var(--text-secondary)',
        css: 'var(--accent-purple)', html: 'var(--accent-orange)', svg: 'var(--accent-cyan)',
      }
      const color = colorMap[ext] || 'var(--text-tertiary)'
      return h('svg', { viewBox: '0 0 24 24', fill: 'none', stroke: color, 'stroke-width': '2', class: 'tree-icon' }, [
        h('path', { d: 'M14.5 2H6a2 2 0 0 0-2 2v16a2 2 0 0 0 2 2h12a2 2 0 0 0 2-2V7.5L14.5 2z' }),
        h('polyline', { points: '14 2 14 8 20 8' }),
      ])
    }

    return () => {
      const indent = (props.depth + 1) * 16
      const nodes: any[] = []

      // 当前节点行
      nodes.push(
        h(
          'div',
          {
            class: ['tree-item', { active: props.entry.path === props.activePath }],
            style: { paddingLeft: indent + 'px' },
            onClick: handleClick,
            onContextmenu: handleContextmenu,
          },
          [
            props.entry.isDirectory
              ? h('svg', {
                  viewBox: '0 0 24 24', fill: 'none', stroke: 'currentColor', 'stroke-width': '2',
                  class: ['tree-arrow', { expanded: isExpanded.value }],
                }, [h('polyline', { points: '9 18 15 12 9 6' })])
              : h('span', { class: 'tree-spacer' }),
            fileIcon(props.entry),
            h('span', { class: 'tree-name' }, props.entry.name),
          ]
        )
      )

      // 子节点
      if (props.entry.isDirectory && isExpanded.value) {
        for (const child of children.value) {
          nodes.push(
            h(TreeNode, {
              key: child.path,
              entry: child,
              depth: props.depth + 1,
              expandedDirs: props.expandedDirs,
              childrenCache: props.childrenCache,
              activePath: props.activePath,
              onToggle: (e: FileEntry) => emit('toggle', e),
              onSelect: (e: FileEntry) => emit('select', e),
              onContextmenu: (entry: FileEntry, e: MouseEvent) => emit('contextmenu', entry, e),
            })
          )
        }
      }

      return nodes
    }
  },
})
</script>

<style scoped>
.file-explorer {
  display: flex;
  flex-direction: column;
  flex: 1;
  min-width: 0;
  min-height: 0;
  overflow: hidden;
  font-family: var(--font-sans);
}

.explorer-header {
  height: 30px;
  display: flex;
  align-items: center;
  justify-content: space-between;
  padding: 0 12px;
  border-bottom: 1px solid var(--divider-primary);
  flex-shrink: 0;
}

.explorer-header h3 {
  font-size: 11px;
  text-transform: uppercase;
  letter-spacing: 0.5px;
  color: #999999;
  font-weight: 600;
}

.header-actions {
  display: flex;
  align-items: center;
  gap: 2px;
}

.icon-btn {
  width: 22px;
  height: 22px;
  display: flex;
  align-items: center;
  justify-content: center;
  border: none;
  background: transparent;
  color: #6e6e6e;
  cursor: pointer;
  border-radius: var(--radius-sm);
  transition: all var(--transition-fast);
}

.icon-btn:hover {
  color: #ffffff;
}

.icon-btn.active {
  color: #818CF8;
}

.icon-btn svg {
  width: 13px;
  height: 13px;
}

.root-label {
  height: 24px;
  padding: 0 10px;
  display: flex;
  align-items: center;
  gap: 4px;
  cursor: pointer;
  font-size: 12px;
  font-weight: 600;
  color: #999999;
  text-transform: uppercase;
  letter-spacing: 0.3px;
}

.root-label:hover {
  color: #ffffff;
  background: var(--bg-hover);
}

.root-label svg {
  width: 11px;
  height: 11px;
  transition: transform var(--transition-fast);
}

.root-label svg.expanded {
  transform: rotate(90deg);
}

.tree-body {
  flex: 1;
  overflow-y: auto;
  padding: 2px 0;
}

/* TreeNode styles (global for the recursive component) */
:deep(.tree-item) {
  height: 22px;
  display: flex;
  align-items: center;
  gap: 3px;
  cursor: pointer;
  font-size: 13px;
  color: #999999;
  transition: background var(--transition-fast);
  user-select: none;
  font-family: var(--font-sans);
}

:deep(.tree-item:hover) {
  background: var(--bg-hover);
  color: #ffffff;
}

:deep(.tree-item.active) {
  background: #094771;
  color: #ffffff;
}

:deep(.tree-arrow) {
  width: 12px;
  height: 12px;
  flex-shrink: 0;
  transition: transform var(--transition-fast);
}

:deep(.tree-arrow.expanded) {
  transform: rotate(90deg);
}

:deep(.tree-spacer) {
  width: 12px;
  flex-shrink: 0;
}

:deep(.tree-icon) {
  width: 14px;
  height: 14px;
  flex-shrink: 0;
}

:deep(.tree-name) {
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}

/* 文件右键菜单 */
.file-context-menu {
  position: fixed;
  z-index: 1000;
  border: 1px solid #3a3a3a;
  border-radius: 6px;
  padding: 4px 0;
  min-width: 140px;
  box-shadow: 0 4px 12px rgba(0, 0, 0, 0.4);
  font-family: var(--font-sans);
}

.file-context-menu .context-menu-item {
  display: flex;
  align-items: center;
  gap: 8px;
  padding: 6px 12px;
  font-size: 12px;
  color: #cccccc;
  cursor: pointer;
  transition: background 0.1s;
  white-space: nowrap;
}

.file-context-menu .context-menu-item:hover {
  background: #094771;
  color: #ffffff;
}

.file-context-menu .context-menu-item svg {
  flex-shrink: 0;
  opacity: 0.7;
}
</style>

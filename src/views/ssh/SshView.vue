<template>
  <div class="ssh-view">
    <!-- 左侧栏容器 (控制宽度动画) -->
    <div class="sidebar-wrapper" :class="{ collapsed: !sidebarVisible }">
      <SshSidebar
        :active-page="activeNavPage"
        :connections="store.connections"
        :active-conn-id="store.activeSession?.connectionId"
        @navigate="handleNavigate"
        @connect-remote="handleSidebarConnect"
        @edit-connection="editConnection"
      />
    </div>

    <!-- 主终端区域 -->
    <div class="ssh-main">
      <!-- 标签栏 -->
      <div class="term-tabs">
        <div class="tabs-scroll">
          <!-- Home标签 (固定不可关闭) -->
          <button
            class="home-tab"
            :class="{ active: showHome }"
            @click="goHome"
          >
            <svg class="home-icon" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2">
              <path d="M3 9l9-7 9 7v11a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2z"/>
              <polyline points="9 22 9 12 15 12 15 22"/>
            </svg>
            Home
          </button>

          <!-- 终端标签 -->
          <div
            v-for="s in store.sessions"
            :key="s.id"
            class="term-tab"
            :class="{ active: s.id === store.activeSessionId && !showHome }"
            @click="activateTerminal(s.id)"
            @contextmenu.prevent="showTabContextMenu($event, s.id)"
          >
            <svg v-if="s.type === 'local'" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" width="12" height="12"><polyline points="4 17 10 11 4 5"/><line x1="12" y1="19" x2="20" y2="19"/></svg>
            <svg v-else viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" width="12" height="12"><rect x="2" y="2" width="20" height="8" rx="2"/><rect x="2" y="14" width="20" height="8" rx="2"/><line x1="6" y1="6" x2="6.01" y2="6"/><line x1="6" y1="18" x2="6.01" y2="18"/></svg>
            <span class="tab-label">{{ s.name }}</span>
            <button class="tab-close" @click.stop="store.closeSession(s.id)">
              <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2"><line x1="18" y1="6" x2="6" y2="18"/><line x1="6" y1="6" x2="18" y2="18"/></svg>
            </button>
          </div>

          <!-- 加号按钮 (在终端标签后面, 随标签自适应) -->
          <button class="tab-add-btn" title="新建标签" @click="goHome">
            <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" width="14" height="14"><line x1="12" y1="5" x2="12" y2="19"/><line x1="5" y1="12" x2="19" y2="12"/></svg>
          </button>
        </div>

        <div class="tabs-actions">
          <!-- 侧栏切换按钮 -->
          <button
            class="tab-action-btn"
            :class="{ active: sidebarVisible }"
            title="切换侧栏"
            @click="toggleSidebar"
          >
            <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" width="14" height="14"><rect x="3" y="3" width="18" height="18" rx="2"/><line x1="9" y1="3" x2="9" y2="21"/></svg>
          </button>
          <!-- 目录面板开关 -->
          <button
            class="tab-action-btn"
            :class="{ active: showDirPanel }"
            title="文件目录"
            @click="showDirPanel = !showDirPanel"
          >
            <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" width="14" height="14"><path d="M22 19a2 2 0 0 1-2 2H4a2 2 0 0 1-2-2V5a2 2 0 0 1 2-2h5l2 3h9a2 2 0 0 1 2 2z"/></svg>
          </button>
        </div>
      </div>

      <!-- 内容区包装器: flex:1 + position:relative 为内部绝对定位提供参照 -->
      <div class="content-area">
        <!-- 终端内容区 (始终渲染以保持终端实例, 被quick-start覆盖或隐藏) -->
        <div class="term-content" v-if="store.sessions.length > 0" v-show="!showHome">
          <template v-for="s in store.sessions" :key="s.id">
            <LocalTerminal
              v-if="s.type === 'local'"
              :pty-id="s.id"
              :visible="s.id === store.activeSessionId && !showHome"
              v-show="s.id === store.activeSessionId"
              @exit="handleLocalExit(s.id, $event)"
            />
            <RemoteTerminal
              v-if="s.type === 'remote'"
              :ssh-id="s.id"
              :visible="s.id === store.activeSessionId && !showHome"
              v-show="s.id === store.activeSessionId"
              @close="handleRemoteClose(s.id)"
            />
          </template>
        </div>

        <!-- Quick Start 页面 -->
        <div v-if="showHome || store.sessions.length === 0" class="quick-start">
          <div class="qs-header">
            <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" width="18" height="18"><polygon points="13 2 3 14 12 14 11 22 21 10 12 10 13 2"/></svg>
            <span>Quick Start</span>
          </div>

          <div class="qs-search">
            <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" width="14" height="14"><circle cx="11" cy="11" r="8"/><line x1="21" y1="21" x2="16.65" y2="16.65"/></svg>
            <input v-model="qsSearch" placeholder="搜索终端或连接..." class="qs-input" />
          </div>

          <!-- 本地终端 -->
          <div class="qs-section">
            <div class="qs-section-title">本地终端</div>
            <div class="qs-grid">
              <div
                v-for="shell in filteredShells"
                :key="shell"
                class="qs-card"
                @click="openLocalShell(shell)"
              >
                <div class="qs-card-icon local">
                  <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" width="20" height="20"><polyline points="4 17 10 11 4 5"/><line x1="12" y1="19" x2="20" y2="19"/></svg>
                </div>
                <span class="qs-card-label">{{ shell }}</span>
              </div>
            </div>
          </div>

          <!-- 远程连接 -->
          <div class="qs-section">
            <div class="qs-section-title">远程连接</div>
            <div class="qs-grid">
              <div
                v-for="conn in filteredConnections"
                :key="conn.id"
                class="qs-card"
                @click="connectRemote(conn)"
                @contextmenu.prevent="editConnection(conn)"
              >
                <div class="qs-card-icon remote">
                  <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" width="20" height="20"><rect x="2" y="2" width="20" height="8" rx="2"/><rect x="2" y="14" width="20" height="8" rx="2"/><line x1="6" y1="6" x2="6.01" y2="6"/><line x1="6" y1="18" x2="6.01" y2="18"/></svg>
                </div>
                <span class="qs-card-label">{{ conn.name }}</span>
                <span class="qs-card-meta">{{ conn.host }}</span>
              </div>
            </div>
          </div>

          <div v-if="filteredShells.length === 0 && filteredConnections.length === 0" class="qs-empty">
            没有匹配的结果
          </div>
        </div>
      </div>
    </div>

    <!-- 右侧目录面板 (可切换) -->
    <div v-if="showDirPanel" class="dir-panel-wrapper">
      <DirectoryPanel />
    </div>

    <!-- 连接弹窗 -->
    <ConnectionModal
      v-if="showModal"
      :edit-data="editingConnection"
      @close="closeModal"
      @save="handleSaveConnection"
    />

    <!-- 标签右键菜单 -->
    <Teleport to="body">
      <div
        v-if="tabCtxMenu.visible"
        class="tab-ctx-menu"
        :style="{ left: tabCtxMenu.x + 'px', top: tabCtxMenu.y + 'px' }"
        @click="tabCtxMenu.visible = false"
        @contextmenu.prevent
      >
        <div class="tab-ctx-item" @click="handleTabCtxAction('closeCurrent')">
          <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" width="14" height="14"><line x1="18" y1="6" x2="6" y2="18"/><line x1="6" y1="6" x2="18" y2="18"/></svg>
          关闭当前
        </div>
        <div class="tab-ctx-item" @click="handleTabCtxAction('closeLeft')">
          <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" width="14" height="14"><polyline points="15 18 9 12 15 6"/></svg>
          关闭左侧
        </div>
        <div class="tab-ctx-item" @click="handleTabCtxAction('closeRight')">
          <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" width="14" height="14"><polyline points="9 18 15 12 9 6"/></svg>
          关闭右侧
        </div>
        <div class="tab-ctx-sep"></div>
        <div class="tab-ctx-item danger" @click="handleTabCtxAction('closeAll')">
          <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" width="14" height="14"><rect x="3" y="3" width="18" height="18" rx="2"/><line x1="9" y1="9" x2="15" y2="15"/><line x1="15" y1="9" x2="9" y2="15"/></svg>
          关闭全部
        </div>
      </div>
    </Teleport>
  </div>
</template>

<script setup lang="ts">
import { ref, computed, watch, onMounted, onUnmounted } from 'vue'
import LocalTerminal from '@/components/ssh/LocalTerminal.vue'
import RemoteTerminal from '@/components/ssh/RemoteTerminal.vue'
import ConnectionModal from '@/components/ssh/ConnectionModal.vue'
import DirectoryPanel from '@/components/ssh/DirectoryPanel.vue'
import SshSidebar from '@/components/ssh/SshSidebar.vue'
import { useSSHStore, type SSHConnection } from '@/stores/ssh'

const store = useSSHStore()

// ─── 布局状态 ──────────────────────────────────
const showDirPanel = ref(false)
const showHome = ref(true)
const sidebarVisible = ref(true)
const activeNavPage = ref('home')
const showModal = ref(false)
const editingConnection = ref<any>(undefined)

const localShells = ['PowerShell', 'Git Bash', 'CMD', 'WSL']

// ─── 侧栏导航 ──────────────────────────────────
function handleNavigate(page: string) {
  switch (page) {
    case 'home':
      goHome()
      break
    case 'new-remote':
      // 打开新建远程连接弹窗
      editConnection(null)
      break
    case 'remote-mgr':
      // 远程管理 → 回到首页显示连接列表
      goHome()
      activeNavPage.value = 'remote-mgr'
      break
    case 'local':
      // 本地终端 → 回到首页显示本地终端
      goHome()
      activeNavPage.value = 'local'
      break
    case 'settings':
      goHome()
      activeNavPage.value = 'settings'
      break
  }
}

function handleSidebarConnect(connId: string) {
  const conn = store.connections.find(c => c.id === connId)
  if (conn) {
    connectRemote(conn)
  }
}

// ─── 页面切换 ──────────────────────────────────
function goHome() {
  showHome.value = true
  sidebarVisible.value = true
  activeNavPage.value = 'home'
}

function activateTerminal(sessionId: string) {
  showHome.value = false
  sidebarVisible.value = false
  store.switchSession(sessionId)
}

function toggleSidebar() {
  sidebarVisible.value = !sidebarVisible.value
}

// ─── Quick Start 搜索过滤 ──────────────────────
const qsSearch = ref('')

const filteredShells = computed(() => {
  const q = qsSearch.value.toLowerCase().trim()
  if (!q) return localShells
  return localShells.filter(s => s.toLowerCase().includes(q))
})

const filteredConnections = computed(() => {
  const q = qsSearch.value.toLowerCase().trim()
  if (!q) return store.connections
  return store.connections.filter(c =>
    c.name.toLowerCase().includes(q) ||
    c.host.toLowerCase().includes(q) ||
    c.username.toLowerCase().includes(q)
  )
})

// ─── 本地终端 ─────────────────────────────────
async function openLocalShell(shellName: string) {
  try {
    await store.createLocalTerminal(shellName)
    showHome.value = false
    sidebarVisible.value = false
  } catch (err: any) {
    console.error('[openLocalShell] Failed:', shellName, err)
  }
}

function handleLocalExit(id: string, _exitCode: number) {
  store.removeSession(id)
}

// ─── 远程连接 ─────────────────────────────────
async function connectRemote(conn: SSHConnection) {
  try {
    await store.connectRemote(conn.id, 80, 24)
    showHome.value = false
    sidebarVisible.value = false
  } catch (err: any) {
    console.error('SSH connection failed:', err)
  }
}

function handleRemoteClose(id: string) {
  store.removeSession(id)
}

// ─── 连接管理 ─────────────────────────────────
function editConnection(conn: SSHConnection | null) {
  editingConnection.value = conn ? { ...conn } : undefined
  showModal.value = true
}

function closeModal() {
  showModal.value = false
  editingConnection.value = undefined
}

function handleSaveConnection(data: any) {
  if (data.id) {
    store.updateConnection(data.id, data)
  } else {
    store.addConnection(data)
  }
  closeModal()
}

// ─── 标签右键菜单 ──────────────────────────────
const tabCtxMenu = ref({ visible: false, x: 0, y: 0, targetId: '' })

function showTabContextMenu(e: MouseEvent, id: string) {
  tabCtxMenu.value = { visible: true, x: e.clientX, y: e.clientY, targetId: id }
}

function handleTabCtxAction(action: string) {
  const targetId = tabCtxMenu.value.targetId
  tabCtxMenu.value.visible = false
  store.handleTabContextAction(action, targetId)
}

function dismissTabCtxMenu() {
  tabCtxMenu.value.visible = false
}

// ─── 自动回到首页 ──────────────────────────────
// 当所有会话关闭时, 自动回到 Home
watch(() => store.sessions.length, (len) => {
  if (len === 0) {
    goHome()
  }
})

onMounted(() => {
  document.addEventListener('click', dismissTabCtxMenu)
})

onUnmounted(() => {
  document.removeEventListener('click', dismissTabCtxMenu)
})
</script>

<style scoped>
.ssh-view {
  display: flex;
  flex: 1;
  overflow: hidden;
  background: #111111;
  position: relative;
  min-height: 0;
}

/* ─── Sidebar Wrapper (控制显示/隐藏动画) ─── */
.sidebar-wrapper {
  width: 240px;
  flex-shrink: 0;
  overflow: hidden;
  transition: width 0.2s ease;
  position: relative;
  background: #000000;
}

.sidebar-wrapper.collapsed {
  width: 0;
}

/* ─── Terminal Area ─── */
.ssh-main {
  flex: 1;
  display: flex;
  flex-direction: column;
  overflow: hidden;
  background: #111111;
  position: relative;
  min-width: 0;
  min-height: 0;
}

/* ─── Content Area (终端和Quick Start的容器) ─── */
.content-area {
  flex: 1;
  position: relative;
  overflow: hidden;
  min-height: 0;
}

/* ─── Tab Bar ─── */
.term-tabs {
  height: 34px;
  display: flex;
  align-items: center;
  background: var(--bg-surface);
  border-bottom: 1px solid var(--border-default);
  flex-shrink: 0;
  overflow: hidden;
  position: relative;
  z-index: 20;
}

.tabs-scroll {
  flex: 1;
  display: flex;
  align-items: flex-end;
  gap: 1px;
  padding: 0 4px;
  overflow-x: auto;
  height: 100%;
}

.tabs-scroll::-webkit-scrollbar {
  display: none;
}

.tabs-actions {
  display: flex;
  align-items: center;
  gap: 2px;
  padding: 0 6px;
  flex-shrink: 0;
}

/* Home标签 - 固定不可关闭 */
.home-tab {
  height: 30px;
  padding: 0 12px;
  display: flex;
  align-items: center;
  gap: 6px;
  border: 1px solid transparent;
  border-bottom: none;
  border-radius: var(--radius-sm) var(--radius-sm) 0 0;
  background: transparent;
  color: var(--text-tertiary);
  cursor: pointer;
  font-size: 12px;
  font-family: var(--font-sans);
  white-space: nowrap;
  flex-shrink: 0;
  transition: all var(--transition-fast);
}

.home-tab:hover {
  color: var(--text-secondary);
  background: var(--bg-hover);
}

.home-tab.active {
  color: var(--text-primary);
  background: #111111;
  border-color: var(--border-default);
  margin-bottom: -1px;
  padding-bottom: 1px;
}

.home-icon {
  width: 14px;
  height: 14px;
  color: var(--accent-blue);
}

/* 加号按钮 */
.tab-add-btn {
  width: 26px;
  height: 26px;
  display: flex;
  align-items: center;
  justify-content: center;
  border: none;
  background: transparent;
  color: var(--text-tertiary);
  cursor: pointer;
  border-radius: var(--radius-sm);
  transition: all var(--transition-fast);
  flex-shrink: 0;
  margin-left: 2px;
  margin-bottom: 2px;
}

.tab-add-btn:hover {
  background: var(--bg-hover);
  color: var(--text-secondary);
}

.tab-action-btn {
  width: 26px;
  height: 26px;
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

.tab-action-btn:hover {
  background: var(--bg-hover);
  color: var(--text-secondary);
}

.tab-action-btn.active {
  color: var(--accent-blue);
}

.term-tab {
  height: 30px;
  padding: 0 10px;
  display: flex;
  align-items: center;
  gap: 6px;
  border: 1px solid transparent;
  border-bottom: none;
  border-radius: var(--radius-sm) var(--radius-sm) 0 0;
  background: transparent;
  color: var(--text-tertiary);
  cursor: pointer;
  font-size: 12px;
  font-family: var(--font-sans);
  white-space: nowrap;
  flex-shrink: 0;
  transition: all var(--transition-fast);
}

.term-tab:hover {
  color: var(--text-secondary);
  background: var(--bg-hover);
}

.term-tab.active {
  color: var(--text-primary);
  background: #111111;
  border-color: var(--border-default);
  margin-bottom: -1px;
  padding-bottom: 1px;
}

.tab-label {
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
  max-width: 120px;
}

.tab-close {
  width: 16px;
  height: 16px;
  display: flex;
  align-items: center;
  justify-content: center;
  border: none;
  background: transparent;
  border-radius: 3px;
  color: var(--text-tertiary);
  cursor: pointer;
  opacity: 0;
  transition: opacity var(--transition-fast);
}

.term-tab:hover .tab-close,
.term-tab.active .tab-close {
  opacity: 1;
}

.tab-close:hover {
  background: var(--bg-active);
  color: var(--accent-red);
}

.tab-close svg {
  width: 10px;
  height: 10px;
}

.term-content {
  position: absolute;
  top: 0;
  left: 0;
  right: 0;
  bottom: 0;
  overflow: hidden;
}

/* ─── Directory Panel ─── */
.dir-panel-wrapper {
  width: 280px;
  background: var(--bg-surface);
  border-left: 1px solid var(--border-default);
  flex-shrink: 0;
  overflow: hidden;
}

/* ─── Quick Start ─── */
.quick-start {
  position: absolute;
  top: 0;
  left: 0;
  right: 0;
  bottom: 0;
  display: flex;
  flex-direction: column;
  align-items: center;
  padding: 40px 24px;
  overflow-y: auto;
  background: #111111;
  z-index: 10;
}

.qs-header {
  display: flex;
  align-items: center;
  gap: 8px;
  color: var(--accent-blue);
  font-size: 18px;
  font-weight: 600;
  margin-bottom: 24px;
}

.qs-search {
  display: flex;
  align-items: center;
  gap: 8px;
  width: 100%;
  max-width: 520px;
  height: 36px;
  padding: 0 12px;
  border: 1px solid var(--border-default);
  border-radius: var(--radius-md);
  background: var(--bg-surface);
  color: var(--text-tertiary);
  margin-bottom: 32px;
  transition: border-color var(--transition-fast);
}

.qs-search:focus-within {
  border-color: var(--accent-blue);
}

.qs-input {
  flex: 1;
  border: none;
  background: transparent;
  color: var(--text-primary);
  font-size: 13px;
  font-family: var(--font-sans);
  outline: none;
}

.qs-input::placeholder {
  color: var(--text-tertiary);
}

.qs-section {
  width: 100%;
  max-width: 520px;
  margin-bottom: 28px;
}

.qs-section-title {
  font-size: 11px;
  font-weight: 600;
  text-transform: uppercase;
  letter-spacing: 0.5px;
  color: var(--text-tertiary);
  margin-bottom: 12px;
}

.qs-grid {
  display: grid;
  grid-template-columns: repeat(auto-fill, minmax(90px, 1fr));
  gap: 12px;
}

.qs-card {
  display: flex;
  flex-direction: column;
  align-items: center;
  gap: 8px;
  padding: 16px 8px;
  border-radius: var(--radius-md);
  border: 1px solid transparent;
  cursor: pointer;
  transition: all var(--transition-fast);
}

.qs-card:hover {
  background: var(--bg-hover);
  border-color: var(--border-default);
}

.qs-card-icon {
  width: 48px;
  height: 48px;
  display: flex;
  align-items: center;
  justify-content: center;
  border-radius: var(--radius-lg);
  border: 1px solid var(--border-default);
}

.qs-card-icon.local {
  background: rgba(88, 166, 255, 0.08);
  color: var(--accent-blue);
}

.qs-card-icon.remote {
  background: rgba(63, 185, 80, 0.08);
  color: var(--accent-green);
}

.qs-card-label {
  font-size: 12px;
  color: var(--text-primary);
  font-weight: 500;
  text-align: center;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
  max-width: 80px;
}

.qs-card-meta {
  font-size: 10px;
  color: var(--text-tertiary);
  font-family: var(--font-mono);
  text-align: center;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
  max-width: 80px;
}

.qs-empty {
  color: var(--text-tertiary);
  font-size: 13px;
  padding: 20px;
}

/* ─── Tab Context Menu ─── */
.tab-ctx-menu {
  position: fixed;
  z-index: 9999;
  min-width: 140px;
  padding: 4px 0;
  background: var(--bg-elevated, #1c2128);
  border: 1px solid var(--border-default, #30363d);
  border-radius: 6px;
  box-shadow: 0 8px 24px rgba(0, 0, 0, 0.4);
}

.tab-ctx-item {
  display: flex;
  align-items: center;
  gap: 8px;
  padding: 6px 12px;
  font-size: 12px;
  color: var(--text-secondary, #8b949e);
  cursor: pointer;
  transition: background 0.1s;
}

.tab-ctx-item:hover {
  background: var(--bg-hover, #21262d);
  color: var(--text-primary, #e6edf3);
}

.tab-ctx-item.danger:hover {
  background: rgba(248, 81, 73, 0.15);
  color: var(--accent-red, #f85149);
}

.tab-ctx-sep {
  height: 1px;
  margin: 4px 0;
  background: var(--border-default, #30363d);
}
</style>

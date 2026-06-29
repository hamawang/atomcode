<template>
  <div class="ssh-sidebar">
    <!-- 导航按钮 -->
    <div class="nav-section">
      <button
        class="nav-btn"
        :class="{ active: activePage === 'home' }"
        @click="$emit('navigate', 'home')"
      >
        <svg class="nav-icon" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.5">
          <path d="M3 9l9-7 9 7v11a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2z"/>
          <polyline points="9 22 9 12 15 12 15 22"/>
        </svg>
        <span>首页</span>
      </button>

      <button
        class="nav-btn"
        :class="{ active: activePage === 'new-remote' }"
        @click="$emit('navigate', 'new-remote')"
      >
        <svg class="nav-icon" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.5">
          <rect x="2" y="2" width="20" height="8" rx="2"/>
          <rect x="2" y="14" width="20" height="8" rx="2"/>
          <line x1="6" y1="6" x2="6.01" y2="6"/>
          <line x1="6" y1="18" x2="6.01" y2="18"/>
        </svg>
        <span>新建远程</span>
      </button>

      <button
        class="nav-btn"
        :class="{ active: activePage === 'remote-mgr' }"
        @click="$emit('navigate', 'remote-mgr')"
      >
        <svg class="nav-icon" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.5">
          <path d="M17 21v-2a4 4 0 0 0-4-4H5a4 4 0 0 0-4 4v2"/>
          <circle cx="9" cy="7" r="4"/>
          <path d="M23 21v-2a4 4 0 0 0-3-3.87"/>
          <path d="M16 3.13a4 4 0 0 1 0 7.75"/>
        </svg>
        <span>远程管理</span>
      </button>

      <button
        class="nav-btn"
        :class="{ active: activePage === 'local' }"
        @click="$emit('navigate', 'local')"
      >
        <svg class="nav-icon" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.5">
          <path d="M22 19a2 2 0 0 1-2 2H4a2 2 0 0 1-2-2V5a2 2 0 0 1 2-2h5l2 3h9a2 2 0 0 1 2 2z"/>
        </svg>
        <span>本地终端</span>
      </button>

      <button
        class="nav-btn"
        :class="{ active: activePage === 'settings' }"
        @click="$emit('navigate', 'settings')"
      >
        <svg class="nav-icon" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.5">
          <circle cx="12" cy="12" r="3"/>
          <path d="M19.4 15a1.65 1.65 0 0 0 .33 1.82l.06.06a2 2 0 0 1 0 2.83 2 2 0 0 1-2.83 0l-.06-.06a1.65 1.65 0 0 0-1.82-.33 1.65 1.65 0 0 0-1 1.51V21a2 2 0 0 1-2 2 2 2 0 0 1-2-2v-.09A1.65 1.65 0 0 0 9 19.4a1.65 1.65 0 0 0-1.82.33l-.06.06a2 2 0 0 1-2.83 0 2 2 0 0 1 0-2.83l.06-.06a1.65 1.65 0 0 0 .33-1.82 1.65 1.65 0 0 0-1.51-1H3a2 2 0 0 1-2-2 2 2 0 0 1 2-2h.09A1.65 1.65 0 0 0 4.6 9a1.65 1.65 0 0 0-.33-1.82l-.06-.06a2 2 0 0 1 0-2.83 2 2 0 0 1 2.83 0l.06.06a1.65 1.65 0 0 0 1.82.33H9a1.65 1.65 0 0 0 1-1.51V3a2 2 0 0 1 2-2 2 2 0 0 1 2 2v.09a1.65 1.65 0 0 0 1 1.51 1.65 1.65 0 0 0 1.82-.33l.06-.06a2 2 0 0 1 2.83 0 2 2 0 0 1 0 2.83l-.06.06a1.65 1.65 0 0 0-.33 1.82V9a1.65 1.65 0 0 0 1.51 1H21a2 2 0 0 1 2 2 2 2 0 0 1-2 2h-.09a1.65 1.65 0 0 0-1.51 1z"/>
        </svg>
        <span>设置</span>
      </button>
    </div>

    <!-- 远程连接列表 -->
    <div class="conn-section">
      <div class="section-label">远程连接</div>
      <div class="conn-items">
        <div
          v-for="conn in connections"
          :key="conn.id"
          class="conn-item"
          :class="{ active: conn.id === activeConnId }"
          @click="$emit('connect-remote', conn.id)"
          @contextmenu.prevent="$emit('edit-connection', conn)"
        >
          <svg class="conn-icon" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2">
            <rect x="2" y="2" width="20" height="8" rx="2"/>
            <rect x="2" y="14" width="20" height="8" rx="2"/>
            <line x1="6" y1="6" x2="6.01" y2="6"/>
            <line x1="6" y1="18" x2="6.01" y2="18"/>
          </svg>
          <div class="conn-info">
            <span class="conn-name">{{ conn.name }}</span>
            <span class="conn-host">{{ conn.host }}</span>
          </div>
        </div>
        <div v-if="connections.length === 0" class="conn-empty">暂无远程连接</div>
      </div>
    </div>

    <!-- 底部用户信息 -->
    <div class="sidebar-footer">
      <div class="user-info">
        <div class="user-avatar">
          <img src="https://api.dicebear.com/7.x/avataaars/svg?seed=Miku" alt="avatar" />
        </div>
        <span class="user-name">Miku</span>
      </div>
    </div>
  </div>
</template>

<script setup lang="ts">
import type { SSHConnection } from '@/stores/ssh'

defineProps<{
  activePage: string
  connections: SSHConnection[]
  activeConnId?: string
}>()

defineEmits<{
  navigate: [page: string]
  'connect-remote': [connId: string]
  'edit-connection': [conn: SSHConnection]
}>()
</script>

<style scoped>
.ssh-sidebar {
  width: 240px;
  background: #000000;
  display: flex;
  flex-direction: column;
  flex-shrink: 0;
  border-right: 1px solid #1a1a1a;
  overflow: hidden;
}

.nav-section {
  padding: 12px;
  flex-shrink: 0;
}

.nav-btn {
  width: 100%;
  padding: 7px 12px;
  background: transparent;
  color: #999999;
  border: none;
  border-radius: var(--radius-sm);
  font-size: 13px;
  cursor: pointer;
  display: flex;
  align-items: center;
  gap: 10px;
  transition: all var(--transition-fast);
  font-family: var(--font-sans);
  text-align: left;
  margin-bottom: 2px;
  font-weight: 400;
}

.nav-btn:hover { background: #1a1a1a; color: #ffffff; }
.nav-btn.active { background: #1a1a1a; color: #ffffff; }

.nav-icon { width: 16px; height: 16px; flex-shrink: 0; }

/* Connection Section */
.conn-section {
  flex: 1;
  overflow-y: auto;
  border-top: 1px solid #1a1a1a;
}

.section-label {
  font-size: 11px;
  text-transform: uppercase;
  letter-spacing: 0.5px;
  color: #606060;
  padding: 10px 12px 6px;
  font-weight: 600;
}

.conn-items {
  display: flex;
  flex-direction: column;
  gap: 1px;
  padding: 0 8px 8px;
}

.conn-item {
  min-height: 34px;
  padding: 6px 10px;
  display: flex;
  align-items: center;
  gap: 8px;
  border-radius: var(--radius-sm);
  cursor: pointer;
  transition: background 0.15s;
}

.conn-item:hover { background: #1a1a1a; }
.conn-item.active { background: #252525; }

.conn-icon {
  width: 16px;
  height: 16px;
  flex-shrink: 0;
  color: #4ec9b0;
}

.conn-info {
  flex: 1;
  min-width: 0;
  overflow: hidden;
}

.conn-name {
  font-size: 13px;
  color: #cccccc;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
  display: block;
}

.conn-host {
  font-size: 11px;
  color: #606060;
  font-family: var(--font-mono);
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
  display: block;
}

.conn-empty {
  padding: 12px;
  font-size: 12px;
  color: #505050;
  text-align: center;
}

/* Footer */
.sidebar-footer {
  display: flex;
  align-items: center;
  padding: 10px 12px;
  border-top: 1px solid #1a1a1a;
  flex-shrink: 0;
}

.user-info { display: flex; align-items: center; gap: 8px; }

.user-avatar {
  width: 24px;
  height: 24px;
  border-radius: 50%;
  overflow: hidden;
  background: var(--accent-gradient);
  display: flex;
  align-items: center;
  justify-content: center;
}

.user-avatar img { width: 100%; height: 100%; object-fit: cover; }
.user-name { font-size: 12px; color: #cccccc; font-weight: 400; }
</style>

<template>
  <div class="work-sidebar">
    <!-- 导航按钮 -->
    <div class="nav-section">
      <button class="nav-btn" :class="{ active: activePage === 'home' }" @click="$emit('new-chat'); $emit('navigate', 'home')">
        <svg class="nav-icon" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.5">
          <path d="M21 11.5a8.38 8.38 0 0 1-.9 3.8 8.5 8.5 0 0 1-7.6 4.7 8.38 8.38 0 0 1-3.8-.9L3 21l1.9-5.7a8.38 8.38 0 0 1-.9-3.8 8.5 8.5 0 0 1 4.7-7.6 8.38 8.38 0 0 1 3.8-.9h.5a8.48 8.48 0 0 1 8 8v.5z"/>
          <line x1="12" y1="8" x2="12" y2="16"/>
          <line x1="8" y1="12" x2="16" y2="12"/>
        </svg>
        <span>新建任务</span>
      </button>

      <button class="nav-btn" :class="{ active: activePage === 'skills' }" @click="$emit('navigate', 'skills')">
        <svg class="nav-icon" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.5">
          <path d="M4 19.5A2.5 2.5 0 0 1 6.5 17H20"/>
          <path d="M6.5 2H20v20H6.5A2.5 2.5 0 0 1 4 19.5v-15A2.5 2.5 0 0 1 6.5 2z"/>
        </svg>
        <span>技能</span>
      </button>

      <button class="nav-btn" :class="{ active: activePage === 'automation' }" @click="$emit('navigate', 'automation')">
        <svg class="nav-icon" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.5">
          <circle cx="12" cy="12" r="10"/>
          <polyline points="12 6 12 12 16 14"/>
        </svg>
        <span>定时任务</span>
      </button>

      <button class="nav-btn" :class="{ active: activePage === 'tasks' }" @click="$emit('navigate', 'tasks')">
        <svg class="nav-icon" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.5">
          <line x1="8" y1="6" x2="21" y2="6"/>
          <line x1="8" y1="12" x2="21" y2="12"/>
          <line x1="8" y1="18" x2="21" y2="18"/>
          <line x1="3" y1="6" x2="3.01" y2="6"/>
          <line x1="3" y1="12" x2="3.01" y2="12"/>
          <line x1="3" y1="18" x2="3.01" y2="18"/>
        </svg>
        <span>任务列表</span>
      </button>
    </div>

    <!-- 对话记录（按工作目录分组） -->
    <div class="conv-section">
      <!-- 普通对话（workspace_id 为空） -->
      <template v-if="normalConversations.length > 0">
        <div class="section-label">普通会话</div>
        <div class="conv-items">
          <div
            v-for="conv in normalConversations"
            :key="conv.id"
            class="conv-item"
            :class="{ active: conv.id === currentId }"
            @click="handleConvClick(conv.id)"
          >
            <svg class="conv-icon" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2">
              <path d="M21 15a2 2 0 0 1-2 2H7l-4 4V5a2 2 0 0 1 2-2h14a2 2 0 0 1 2 2z"/>
            </svg>
            <div class="conv-info">
              <template v-if="editingId === conv.id">
                <input
                  ref="editInputRef"
                  v-model="editingTitle"
                  class="conv-title-input"
                  @click.stop
                  @keydown.enter="saveTitle(conv.id)"
                  @keydown.escape="cancelEdit"
                  @blur="saveTitle(conv.id)"
                />
              </template>
              <template v-else>
                <span class="conv-title" @dblclick.stop="startEdit(conv)">{{ conv.title }}</span>
              </template>
            </div>
            <button v-if="editingId !== conv.id" class="conv-delete" @click.stop="$emit('delete', conv.id)" title="删除">
              <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2">
                <polyline points="3 6 5 6 21 6"/>
                <path d="M19 6v14a2 2 0 0 1-2 2H7a2 2 0 0 1-2-2V6m3 0V4a2 2 0 0 1 2-2h4a2 2 0 0 1 2 2v2"/>
              </svg>
            </button>
          </div>
        </div>
      </template>

      <!-- 工作目录对话（每个工作目录一组） -->
      <template v-for="group in workspaceGroups" :key="group.workspaceId">
        <div class="section-label">{{ group.workspaceName }}</div>
        <div class="conv-items">
          <div
            v-for="conv in group.conversations"
            :key="conv.id"
            class="conv-item"
            :class="{ active: conv.id === currentId }"
            @click="handleConvClick(conv.id)"
          >
            <svg class="conv-icon" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2">
              <path d="M22 19a2 2 0 0 1-2 2H4a2 2 0 0 1-2-2V5a2 2 0 0 1 2-2h5l2 3h9a2 2 0 0 1 2 2z"/>
            </svg>
            <div class="conv-info">
              <template v-if="editingId === conv.id">
                <input
                  ref="editInputRef"
                  v-model="editingTitle"
                  class="conv-title-input"
                  @click.stop
                  @keydown.enter="saveTitle(conv.id)"
                  @keydown.escape="cancelEdit"
                  @blur="saveTitle(conv.id)"
                />
              </template>
              <template v-else>
                <span class="conv-title" @dblclick.stop="startEdit(conv)">{{ conv.title }}</span>
              </template>
            </div>
            <button v-if="editingId !== conv.id" class="conv-delete" @click.stop="$emit('delete', conv.id)" title="删除">
              <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2">
                <polyline points="3 6 5 6 21 6"/>
                <path d="M19 6v14a2 2 0 0 1-2 2H7a2 2 0 0 1-2-2V6m3 0V4a2 2 0 0 1 2-2h4a2 2 0 0 1 2 2v2"/>
              </svg>
            </button>
          </div>
        </div>
      </template>

      <div v-if="normalConversations.length === 0 && workspaceGroups.length === 0" class="conv-empty">暂无对话记录</div>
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
import { ref, computed, nextTick } from 'vue'
import type { Conversation, Workspace } from '@/api/client'

const props = defineProps<{
  activePage: string
  conversations: Conversation[]
  currentId: string | null
  workspaces?: Workspace[]
}>()

const emit = defineEmits<{
  navigate: [page: string]
  'new-chat': []
  switch: [id: string]
  delete: [id: string]
  'update-title': [id: string, title: string]
}>()

const editingId = ref<string | null>(null)
const editingTitle = ref('')
const editInputRef = ref<HTMLInputElement | null>(null)

const normalConversations = computed(() =>
  props.conversations.filter(c => !c.workspace_id)
)

const workspaceGroups = computed(() => {
  const map = new Map<string, Conversation[]>()
  for (const c of props.conversations) {
    if (c.workspace_id) {
      if (!map.has(c.workspace_id)) map.set(c.workspace_id, [])
      map.get(c.workspace_id)!.push(c)
    }
  }
  return Array.from(map.entries()).map(([wid, convs]) => {
    const ws = props.workspaces?.find(w => w.id === wid)
    return {
      workspaceId: wid,
      workspaceName: ws?.name || '已删除的工作目录',
      conversations: convs,
    }
  })
})

function handleConvClick(id: string) {
  if (editingId.value !== id) {
    emit('switch', id)
  }
}

function startEdit(conv: Conversation) {
  editingId.value = conv.id
  editingTitle.value = conv.title
  nextTick(() => {
    if (editInputRef.value) {
      editInputRef.value.focus()
      editInputRef.value.select()
    }
  })
}

function saveTitle(id: string) {
  const title = editingTitle.value.trim()
  if (title && editingId.value === id) {
    emit('update-title', id, title)
  }
  cancelEdit()
}

function cancelEdit() {
  editingId.value = null
  editingTitle.value = ''
}
</script>

<style scoped>
.work-sidebar {
  width: 240px;
  display: flex;
  flex-direction: column;
  flex-shrink: 0;
  border-right: 1px solid var(--divider-primary);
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

.nav-btn:hover { background: var(--bg-hover); color: #ffffff; }
.nav-btn.active { color: #ffffff; }

.nav-icon { width: 16px; height: 16px; flex-shrink: 0; }

/* Conversation Section */
.conv-section {
  flex: 1;
  overflow-y: auto;
  border-top: 1px solid var(--divider-primary);
}

.section-label {
  font-size: 11px;
  text-transform: uppercase;
  letter-spacing: 0.5px;
  color: #606060;
  padding: 10px 12px 6px;
  font-weight: 600;
}

.conv-items {
  display: flex;
  flex-direction: column;
  gap: 1px;
  padding: 0 8px 8px;
}

.conv-item {
  min-height: 34px;
  padding: 6px 10px;
  display: flex;
  align-items: center;
  gap: 8px;
  border-radius: var(--radius-sm);
  cursor: pointer;
  transition: background 0.15s;
}

.conv-item:hover { background: var(--bg-hover); }
.conv-item.active { background: var(--bg-hover); }

.conv-icon {
  width: 16px;
  height: 16px;
  flex-shrink: 0;
  color: #606060;
}

.conv-info {
  flex: 1;
  min-width: 0;
  overflow: hidden;
}

.conv-title {
  font-size: 13px;
  color: #cccccc;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
  display: block;
}

.conv-title-input {
  width: 100%;
  border: 1px solid #58a6ff;
  background: var(--bg-hover);
  color: #fff;
  font-size: 13px;
  padding: 2px 6px;
  border-radius: 4px;
  outline: none;
  font-family: var(--font-sans);
}

.conv-delete {
  width: 22px;
  height: 22px;
  display: flex;
  align-items: center;
  justify-content: center;
  border: none;
  background: transparent;
  color: #606060;
  cursor: pointer;
  border-radius: 4px;
  opacity: 0;
  transition: all 0.15s;
  flex-shrink: 0;
}

.conv-item:hover .conv-delete { opacity: 1; }
.conv-delete:hover { background: rgba(248, 81, 73, 0.1); color: #f85149; }
.conv-delete svg { width: 12px; height: 12px; }

.conv-empty {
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
  border-top: 1px solid var(--divider-primary);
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

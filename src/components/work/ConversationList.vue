<template>
  <div class="conversation-list">
    <!-- 新建任务 -->
    <div class="sidebar-section">
      <div class="sidebar-item active" @click="$emit('new-chat')">
        <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2"><line x1="12" y1="5" x2="12" y2="19"/><line x1="5" y1="12" x2="19" y2="12"/></svg>
        新建任务
      </div>
    </div>

    <!-- 对话记录 -->
    <div class="sidebar-section conv-section">
      <div class="section-label">对话记录</div>
      <div class="conv-items">
        <div
          v-for="conv in conversations"
          :key="conv.id"
          class="sidebar-item conv-item"
          :class="{ active: conv.id === currentId }"
          @click="handleConvClick(conv.id)"
        >
          <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2"><path d="M21 15a2 2 0 0 1-2 2H7l-4 4V5a2 2 0 0 1 2-2h14a2 2 0 0 1 2 2z"/></svg>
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
              <span v-if="conv.preview" class="conv-preview">{{ conv.preview }}</span>
            </template>
          </div>
          <button v-if="editingId !== conv.id" class="conv-delete" @click.stop="$emit('delete', conv.id)" title="删除">
            <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2"><polyline points="3 6 5 6 21 6"/><path d="M19 6v14a2 2 0 0 1-2 2H7a2 2 0 0 1-2-2V6m3 0V4a2 2 0 0 1 2-2h4a2 2 0 0 1 2 2v2"/></svg>
          </button>
        </div>
        <div v-if="conversations.length === 0" class="conv-empty">暂无对话记录</div>
      </div>
    </div>
  </div>
</template>

<script setup lang="ts">
import { ref, nextTick } from 'vue'
import type { Conversation } from '@/api/client'

const props = defineProps<{
  conversations: Conversation[]
  currentId: string | null
}>()

const emit = defineEmits<{
  'new-chat': []
  switch: [id: string]
  delete: [id: string]
  'update-title': [id: string, title: string]
}>()

const editingId = ref<string | null>(null)
const editingTitle = ref('')
const editInputRef = ref<HTMLInputElement | null>(null)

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
.conversation-list {
  display: flex;
  flex-direction: column;
  height: 100%;
  overflow: hidden;
}

.sidebar-section {
  padding: 4px 8px;
}

.sidebar-item {
  height: 36px;
  padding: 0 12px;
  display: flex;
  align-items: center;
  gap: 10px;
  border-radius: var(--radius-md);
  cursor: pointer;
  color: var(--text-secondary);
  font-size: 13px;
  transition: all var(--transition-fast);
}

.sidebar-item:hover {
  background: var(--bg-hover);
  color: var(--text-primary);
}

.sidebar-item.active {
  background: var(--bg-elevated);
  color: var(--text-primary);
}

.sidebar-item svg {
  width: 18px;
  height: 18px;
  flex-shrink: 0;
}

.section-label {
  font-size: 11px;
  text-transform: uppercase;
  letter-spacing: 0.5px;
  color: var(--text-tertiary);
  padding: 8px 12px 4px;
  font-weight: 600;
}

.conv-section {
  flex: 1;
  overflow-y: auto;
}

.conv-items {
  display: flex;
  flex-direction: column;
  gap: 1px;
}

.conv-item {
  min-height: 36px;
  height: auto;
  padding: 8px 12px;
  align-items: flex-start;
}

.conv-info {
  flex: 1;
  overflow: hidden;
  display: flex;
  flex-direction: column;
  gap: 2px;
  min-width: 0;
}

.conv-title {
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
  font-size: 13px;
}

.conv-title-input {
  width: 100%;
  border: 1px solid var(--accent-blue);
  background: var(--bg-elevated);
  color: var(--text-primary);
  font-size: 13px;
  padding: 2px 6px;
  border-radius: 4px;
  outline: none;
  font-family: var(--font-sans);
}

.conv-preview {
  font-size: 11px;
  color: var(--text-tertiary);
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.conv-delete {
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
  opacity: 0;
  transition: all var(--transition-fast);
  flex-shrink: 0;
  margin-top: 2px;
}

.sidebar-item:hover .conv-delete {
  opacity: 1;
}

.conv-delete:hover {
  background: rgba(248, 81, 73, 0.1);
  color: var(--accent-red);
}

.conv-delete svg {
  width: 14px;
  height: 14px;
}

.conv-empty {
  padding: 8px 12px;
  font-size: 12px;
  color: var(--text-tertiary);
}
</style>

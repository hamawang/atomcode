<template>
  <BaseModal :visible="visible" title="任务列表" :width="680" @close="$emit('close')">
    <div class="tasks-modal">
      <div class="tabs">
        <button
          v-for="tab in tabs"
          :key="tab.id"
          class="tab-btn"
          :class="{ active: activeTab === tab.id }"
          @click="activeTab = tab.id"
        >
          {{ tab.label }}
          <span v-if="tab.id === 'running' && runningCount > 0" class="tab-badge">{{ runningCount }}</span>
        </button>
      </div>

      <div class="tab-content">
        <!-- 我的任务 -->
        <div v-if="activeTab === 'mine'" class="task-list">
          <div
            v-for="conv in conversations"
            :key="conv.id"
            class="task-item"
            :class="{ active: conv.id === currentId }"
            @click="$emit('switch-conversation', conv.id)"
          >
            <div class="task-status" :class="conv.status">
              <span v-if="conv.status === 'in_progress'" class="spinner"></span>
              <span v-else-if="conv.status === 'completed'">✓</span>
              <span v-else>✕</span>
            </div>
            <div class="task-info">
              <div class="task-title">{{ conv.title }}</div>
              <div class="task-preview">{{ conv.preview || '暂无消息' }}</div>
              <div class="task-time">{{ formatTime(conv.updated_at) }}</div>
            </div>
            <button class="task-delete" @click.stop="$emit('delete-conversation', conv.id)" title="删除">
              <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2"><polyline points="3 6 5 6 21 6"/><path d="M19 6v14a2 2 0 0 1-2 2H7a2 2 0 0 1-2-2V6m3 0V4a2 2 0 0 1 2-2h4a2 2 0 0 1 2 2v2"/></svg>
            </button>
          </div>
          <div v-if="conversations.length === 0" class="empty">暂无任务</div>
        </div>

        <!-- 运行中 -->
        <div v-else-if="activeTab === 'running'" class="task-list">
          <div class="empty">暂无运行中的任务</div>
        </div>

        <!-- 历史 -->
        <div v-else-if="activeTab === 'history'" class="task-list">
          <div class="empty">暂无历史记录</div>
        </div>
      </div>
    </div>
  </BaseModal>
</template>

<script setup lang="ts">
import { ref, computed } from 'vue'
import BaseModal from './BaseModal.vue'
import type { Conversation } from '@/api/client'

const props = defineProps<{
  visible: boolean
  conversations: Conversation[]
  currentId: string | null
}>()

defineEmits<{
  close: []
  'switch-conversation': [id: string]
  'delete-conversation': [id: string]
}>()

const tabs = [
  { id: 'mine', label: '我的任务' },
  { id: 'running', label: '运行中' },
  { id: 'history', label: '执行历史' },
]
const activeTab = ref('mine')

const runningCount = computed(() =>
  props.conversations.filter(c => c.status === 'in_progress').length
)

function formatTime(iso: string) {
  const date = new Date(iso)
  const now = new Date()
  const diff = now.getTime() - date.getTime()
  const minutes = Math.floor(diff / 60000)
  if (minutes < 1) return '刚刚'
  if (minutes < 60) return `${minutes}分钟前`
  const hours = Math.floor(minutes / 60)
  if (hours < 24) return `${hours}小时前`
  const days = Math.floor(hours / 24)
  if (days < 7) return `${days}天前`
  return date.toLocaleDateString('zh-CN')
}
</script>

<style scoped>
.tasks-modal {
  display: flex;
  flex-direction: column;
  gap: 12px;
}

.tabs {
  display: flex;
  gap: 4px;
  border-bottom: 1px solid #21262d;
  padding-bottom: 8px;
}

.tab-btn {
  padding: 6px 14px;
  border: none;
  background: transparent;
  color: #9198a1;
  font-size: 13px;
  cursor: pointer;
  border-radius: 6px;
  display: flex;
  align-items: center;
  gap: 6px;
  transition: all 0.15s;
  font-family: var(--font-sans);
}

.tab-btn:hover {
  background: #21262d;
  color: #e6edf3;
}

.tab-btn.active {
  background: #21262d;
  color: #e6edf3;
}

.tab-badge {
  background: #f85149;
  color: white;
  font-size: 11px;
  padding: 1px 6px;
  border-radius: 10px;
  min-width: 18px;
  text-align: center;
}

.tab-content {
  max-height: 500px;
  overflow-y: auto;
}

.task-list {
  display: flex;
  flex-direction: column;
  gap: 6px;
}

.task-item {
  padding: 12px;
  border-radius: 8px;
  display: flex;
  align-items: flex-start;
  gap: 12px;
  cursor: pointer;
  transition: all 0.15s;
}

.task-item:hover {
  background: #21262d;
}

.task-item.active {
  background: rgba(88, 166, 255, 0.08);
}

.task-status {
  width: 20px;
  height: 20px;
  border-radius: 50%;
  display: flex;
  align-items: center;
  justify-content: center;
  font-size: 10px;
  flex-shrink: 0;
  margin-top: 2px;
}

.task-status.in_progress {
  background: rgba(88, 166, 255, 0.15);
  color: #58a6ff;
}

.task-status.completed {
  background: rgba(63, 185, 80, 0.15);
  color: #3fb950;
}

.task-status.failed {
  background: rgba(248, 81, 73, 0.15);
  color: #f85149;
}

.task-status .spinner {
  width: 12px;
  height: 12px;
  border: 2px solid #30363d;
  border-top-color: #58a6ff;
  border-radius: 50%;
  animation: spin 0.8s linear infinite;
}

@keyframes spin {
  to { transform: rotate(360deg); }
}

.task-info {
  flex: 1;
  min-width: 0;
}

.task-title {
  font-size: 14px;
  font-weight: 500;
  color: #e6edf3;
  margin-bottom: 4px;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.task-preview {
  font-size: 12px;
  color: #6e7681;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
  margin-bottom: 4px;
}

.task-time {
  font-size: 11px;
  color: #484f58;
}

.task-delete {
  width: 28px;
  height: 28px;
  display: flex;
  align-items: center;
  justify-content: center;
  border: none;
  background: transparent;
  color: #6e7681;
  cursor: pointer;
  border-radius: 6px;
  opacity: 0;
  transition: all 0.15s;
  flex-shrink: 0;
}

.task-item:hover .task-delete {
  opacity: 1;
}

.task-delete:hover {
  background: rgba(248, 81, 73, 0.1);
  color: #f85149;
}

.task-delete svg {
  width: 14px;
  height: 14px;
}

.empty {
  padding: 40px 20px;
  text-align: center;
  color: #6e7681;
  font-size: 13px;
}
</style>

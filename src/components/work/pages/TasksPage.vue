<template>
  <div class="tasks-page">
    <div class="page-header">
      <div>
        <h1 class="page-title">任务列表</h1>
        <p class="page-desc">管理你的对话和任务执行记录。</p>
      </div>
    </div>

    <div class="page-tabs">
      <button class="tab-btn" :class="{ active: activeTab === 'my' }" @click="activeTab = 'my'">我的任务</button>
      <button class="tab-btn" :class="{ active: activeTab === 'running' }" @click="activeTab = 'running'">运行中</button>
      <button class="tab-btn" :class="{ active: activeTab === 'history' }" @click="activeTab = 'history'">执行历史</button>
    </div>

    <!-- 我的任务 -->
    <div v-if="activeTab === 'my'" class="task-list">
      <div
        v-for="conv in conversations"
        :key="conv.id"
        class="task-item"
        :class="{ active: conv.id === currentId }"
        @click="$emit('switch-conversation', conv.id)"
      >
        <div class="task-status" :class="conv.status">
          <span v-if="conv.status === 'in_progress'" class="spinner"></span>
          <span v-else-if="conv.status === 'completed'">&#10003;</span>
          <span v-else>&#10007;</span>
        </div>
        <div class="task-info">
          <div class="task-title">{{ conv.title }}</div>
          <div class="task-preview">{{ conv.preview || '暂无消息' }}</div>
        </div>
        <div class="task-time">{{ formatTime(conv.updated_at) }}</div>
        <button class="task-delete" @click.stop="$emit('delete-conversation', conv.id)">
          <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2"><polyline points="3 6 5 6 21 6"/><path d="M19 6v14a2 2 0 0 1-2 2H7a2 2 0 0 1-2-2V6m3 0V4a2 2 0 0 1 2-2h4a2 2 0 0 1 2 2v2"/></svg>
        </button>
      </div>
      <div v-if="conversations.length === 0" class="empty">
        <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.5">
          <path d="M21 15a2 2 0 0 1-2 2H7l-4 4V5a2 2 0 0 1 2-2h14a2 2 0 0 1 2 2z"/>
        </svg>
        <p>暂无任务</p>
      </div>
    </div>

    <!-- 运行中 -->
    <div v-if="activeTab === 'running'" class="task-list">
      <div
        v-for="conv in runningConversations"
        :key="conv.id"
        class="task-item"
        :class="{ active: conv.id === currentId }"
        @click="$emit('switch-conversation', conv.id)"
      >
        <div class="task-status in_progress">
          <span class="spinner"></span>
        </div>
        <div class="task-info">
          <div class="task-title">{{ conv.title }}</div>
          <div class="task-preview">{{ conv.preview || '处理中...' }}</div>
        </div>
        <div class="task-time">{{ formatTime(conv.updated_at) }}</div>
      </div>
      <div v-if="runningConversations.length === 0" class="empty">
        <p>没有运行中的任务</p>
      </div>
    </div>

    <!-- 执行历史 -->
    <div v-if="activeTab === 'history'" class="task-list">
      <div
        v-for="run in automationStore.allHistory.slice(0, 50)"
        :key="run.id"
        class="task-item history-run"
      >
        <div class="task-status" :class="run.status">
          <span v-if="run.status === 'running'" class="spinner"></span>
          <span v-else-if="run.status === 'success'">&#10003;</span>
          <span v-else>&#10007;</span>
        </div>
        <div class="task-info">
          <div class="task-title">{{ run.taskName }}</div>
          <div class="task-preview">{{ run.result || run.error || '-' }}</div>
        </div>
        <div class="task-time">
          {{ formatTime(run.executed_at) }}
          <span v-if="run.duration" class="run-duration">{{ run.duration }}ms</span>
        </div>
      </div>
      <div v-if="automationStore.allHistory.length === 0" class="empty">
        <p>暂无执行记录</p>
      </div>
    </div>
  </div>
</template>

<script setup lang="ts">
import { ref, computed } from 'vue'
import type { Conversation } from '@/api/client'
import { useAutomationStore } from '@/stores/automation'

const props = defineProps<{
  conversations: Conversation[]
  currentId: string | null
}>()

const emit = defineEmits<{
  'switch-conversation': [id: string]
  'delete-conversation': [id: string]
}>()

const automationStore = useAutomationStore()
const activeTab = ref<'my' | 'running' | 'history'>('my')

const runningConversations = computed(() =>
  props.conversations.filter(c => c.status === 'in_progress')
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
.tasks-page {
  padding: 20px 32px;
  max-width: 900px;
  margin: 0 auto;
  width: 100%;
  overflow-y: auto;
  height: 100%;
  background: transparent;
  color: var(--text-primary);
}

.page-header {
  margin-bottom: 28px;
}

.page-title {
  font-size: 24px;
  font-weight: 600;
  color: #fff;
  margin: 0 0 6px 0;
}

.page-desc {
  font-size: 13px;
  color: #808080;
  margin: 0;
}

.page-tabs {
  display: flex;
  align-items: center;
  gap: 24px;
  margin-bottom: 20px;
  padding-bottom: 12px;
  border-bottom: 1px solid var(--divider-secondary);
}

.tab-btn {
  background: transparent;
  border: none;
  color: #808080;
  font-size: 14px;
  cursor: pointer;
  padding: 0;
  font-family: var(--font-sans);
  position: relative;
  font-weight: 600;
  transition: color 0.15s;
}

.tab-btn:hover {
  color: #e0e0e0;
}

.tab-btn.active {
  color: #fff;
}

.tab-btn.active::after {
  content: '';
  position: absolute;
  bottom: -13px;
  left: 0;
  right: 0;
  height: 2px;
  background: #fff;
}

.task-list {
  display: flex;
  flex-direction: column;
  gap: 4px;
}

.task-item {
  padding: 14px 16px;
  border-radius: 8px;
  display: flex;
  align-items: flex-start;
  gap: 12px;
  cursor: pointer;
  transition: background 0.15s;
}

.task-item:hover {
  background: var(--bg-hover);
}

.task-item.active {
  background: var(--bg-hover);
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
  border: 2px solid #333;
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
  color: #fff;
  margin-bottom: 4px;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.task-preview {
  font-size: 12px;
  color: #808080;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.task-time {
  font-size: 11px;
  color: #606060;
  flex-shrink: 0;
  margin-top: 2px;
  display: flex;
  flex-direction: column;
  align-items: flex-end;
  gap: 2px;
}

.run-duration {
  font-size: 10px;
  color: #505050;
}

.history-run .task-time {
  flex-direction: row;
  gap: 6px;
}

.task-delete {
  width: 24px;
  height: 24px;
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
  margin-top: 0;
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
  padding: 80px 20px;
  text-align: center;
  color: #606060;
}

.empty svg {
  width: 48px;
  height: 48px;
  margin-bottom: 12px;
  opacity: 0.5;
}

.empty p {
  margin: 0;
  font-size: 13px;
}
</style>

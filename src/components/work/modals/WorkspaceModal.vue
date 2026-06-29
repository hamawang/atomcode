<template>
  <BaseModal :visible="visible" title="工作区" :width="520" @close="$emit('close')">
    <div class="workspace-modal">
      <div class="workspace-list">
        <div
          v-for="ws in workspaces"
          :key="ws.id"
          class="workspace-item-modal"
          :class="{ active: ws.is_active }"
          @click="handleSelect(ws.id)"
        >
          <span class="ws-icon">📁</span>
          <div class="ws-info">
            <div class="ws-name">{{ ws.name }}</div>
            <div class="ws-path">{{ ws.path }}</div>
          </div>
          <button v-if="ws.is_active" class="active-badge">当前</button>
          <button v-else class="delete-btn" @click.stop="$emit('delete', ws.id)" title="删除">
            <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2"><polyline points="3 6 5 6 21 6"/><path d="M19 6v14a2 2 0 0 1-2 2H7a2 2 0 0 1-2-2V6m3 0V4a2 2 0 0 1 2-2h4a2 2 0 0 1 2 2v2"/></svg>
          </button>
        </div>
        <div v-if="workspaces.length === 0" class="empty-state">
          <div class="empty-icon">📂</div>
          <div>还没有添加工作区</div>
        </div>
      </div>

      <button class="add-btn" @click="handleAddWorkspace">
        <span>+</span> 添加本地文件夹作为工作区
      </button>
    </div>
  </BaseModal>
</template>

<script setup lang="ts">
import BaseModal from './BaseModal.vue'
import type { Workspace } from '@/api/client'

defineProps<{
  visible: boolean
  workspaces: Workspace[]
}>()

const emit = defineEmits<{
  close: []
  select: [id: string]
  delete: [id: string]
  add: []
}>()

function handleSelect(id: string) {
  emit('select', id)
  emit('close')
}

async function handleAddWorkspace() {
  emit('add')
}
</script>

<style scoped>
.workspace-modal {
  display: flex;
  flex-direction: column;
  gap: 16px;
}

.workspace-list {
  display: flex;
  flex-direction: column;
  gap: 6px;
  max-height: 400px;
  overflow-y: auto;
}

.workspace-item-modal {
  padding: 12px;
  border: 1px solid #21262d;
  border-radius: 8px;
  display: flex;
  align-items: center;
  gap: 12px;
  cursor: pointer;
  transition: all 0.15s;
}

.workspace-item-modal:hover {
  background: #21262d;
  border-color: #30363d;
}

.workspace-item-modal.active {
  border-color: #58a6ff;
  background: rgba(88, 166, 255, 0.08);
}

.ws-icon {
  font-size: 24px;
  flex-shrink: 0;
}

.ws-info {
  flex: 1;
  min-width: 0;
}

.ws-name {
  font-size: 14px;
  font-weight: 500;
  color: #e6edf3;
  margin-bottom: 2px;
}

.ws-path {
  font-size: 12px;
  color: #6e7681;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.active-badge {
  padding: 4px 10px;
  background: rgba(88, 166, 255, 0.15);
  color: #58a6ff;
  border: none;
  border-radius: 6px;
  font-size: 12px;
  flex-shrink: 0;
}

.delete-btn {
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

.workspace-item-modal:hover .delete-btn {
  opacity: 1;
}

.delete-btn:hover {
  background: rgba(248, 81, 73, 0.1);
  color: #f85149;
}

.delete-btn svg {
  width: 14px;
  height: 14px;
}

.empty-state {
  padding: 40px 20px;
  text-align: center;
  color: #6e7681;
  font-size: 13px;
}

.empty-icon {
  font-size: 48px;
  margin-bottom: 12px;
  opacity: 0.5;
}

.add-btn {
  width: 100%;
  padding: 12px;
  border: 1px dashed #30363d;
  background: transparent;
  color: #9198a1;
  border-radius: 8px;
  cursor: pointer;
  font-size: 13px;
  display: flex;
  align-items: center;
  justify-content: center;
  gap: 8px;
  transition: all 0.15s;
}

.add-btn:hover {
  border-color: #58a6ff;
  color: #58a6ff;
  background: rgba(88, 166, 255, 0.05);
}
</style>

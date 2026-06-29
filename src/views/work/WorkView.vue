<template>
  <div class="work-view">
    <!-- 侧边栏 -->
    <WorkSidebar
      :active-page="activePage"
      :conversations="chatStore.conversations"
      :current-id="chatStore.currentConversationId"
      @navigate="handleNavigate"
      @new-chat="handleNewChat"
      @switch="handleSwitchConversation"
      @delete="handleDeleteConversation"
      @update-title="handleUpdateTitle"
    />

    <!-- 主内容区 -->
    <div class="work-main">
      <!-- 主页 / 新建任务 -->
      <template v-if="activePage === 'home'">
        <!-- 无会话: 显示 Hero -->
        <div v-if="!chatStore.currentConversationId" class="work-hero">
          <div class="hero-content">
            <h1 class="hero-title">把繁琐的工作交给AI</h1>
            <div class="hero-input-wrapper">
              <ChatInput
                :streaming="chatStore.streaming"
                :models="chatStore.models"
                :selected-model-id="chatStore.selectedModelId"
                :selected-model="chatStore.selectedModel"
                :current-workspace="chatStore.currentWorkspace"
                @send="handleSend"
                @abort="chatStore.abortStream()"
                @update:selected-model-id="chatStore.selectedModelId = $event"
                @open-workspace="handleOpenWorkspaceDropdown"
                @add-workspace="handleAddWorkspace"
              />
            </div>
            <div class="backend-hint" :class="backendStatus">
              <template v-if="backendStatus === 'starting'">
                <span class="spinner"></span> Python 后端启动中...
              </template>
              <template v-else-if="backendStatus === 'ready'">
                <span class="dot green"></span> 后端就绪
              </template>
              <template v-else>
                <span class="dot red"></span> 后端启动失败
              </template>
            </div>
          </div>
        </div>

        <!-- 有会话: 显示聊天 -->
        <template v-else>
          <ChatMessages
            :messages="chatStore.messages"
            :streaming="chatStore.streaming"
          />
          <div class="chat-input-container">
            <ChatInput
              :streaming="chatStore.streaming"
              :models="chatStore.models"
              :selected-model-id="chatStore.selectedModelId"
              :selected-model="chatStore.selectedModel"
              :current-workspace="chatStore.currentWorkspace"
              @send="handleSend"
              @abort="chatStore.abortStream()"
              @update:selected-model-id="chatStore.selectedModelId = $event"
              @open-workspace="handleOpenWorkspaceDropdown"
              @add-workspace="handleAddWorkspace"
            />
          </div>
        </template>
      </template>

      <!-- 技能页面 -->
      <SkillsPage v-else-if="activePage === 'skills'" />

      <!-- 自动化页面 -->
      <AutomationPage v-else-if="activePage === 'automation'" />

      <!-- 任务列表页面 -->
      <TasksPage
        v-else-if="activePage === 'tasks'"
        :conversations="chatStore.conversations"
        :current-id="chatStore.currentConversationId"
        @switch-conversation="handleSwitchConversationFromPage"
        @delete-conversation="handleDeleteConversation"
      />
    </div>

    <!-- 工作区选择下拉 -->
    <div v-if="showWorkspaceMenu" class="workspace-menu">
      <button
        v-for="ws in chatStore.workspaces"
        :key="ws.id"
        class="workspace-menu-item"
        :class="{ active: chatStore.currentWorkspace?.id === ws.id }"
        @click="handleSelectWorkspace(ws.id)"
      >
        {{ ws.name }}
      </button>
      <div class="workspace-menu-divider"></div>
      <button class="workspace-menu-item add-item" @click="handleAddWorkspace">
        <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8">
          <path d="M22 19a2 2 0 0 1-2 2H4a2 2 0 0 1-2-2V5a2 2 0 0 1 2-2h5l2 3h9a2 2 0 0 1 2 2z"/>
          <line x1="12" y1="11" x2="12" y2="17"/>
          <line x1="9" y1="14" x2="15" y2="14"/>
        </svg>
        添加文件夹
      </button>
    </div>
  </div>
</template>

<script setup lang="ts">
import { ref, computed, watch, onMounted, onUnmounted } from 'vue'
import { useAppStore } from '@/stores/app'
import { useChatStore } from '@/stores/chat'
import { useScheduler } from '@/composables/useScheduler'
import WorkSidebar from '@/components/work/WorkSidebar.vue'
import ChatMessages from '@/components/work/ChatMessages.vue'
import ChatInput from '@/components/work/ChatInput.vue'
import SkillsPage from '@/components/work/pages/SkillsPage.vue'
import AutomationPage from '@/components/work/pages/AutomationPage.vue'
import TasksPage from '@/components/work/pages/TasksPage.vue'

const appStore = useAppStore()
const chatStore = useChatStore()

const backendStatus = computed(() => appStore.backendStatus)
const activePage = ref<string>('home')
const showWorkspaceMenu = ref(false)

// 初始化定时任务调度器
useScheduler()

onMounted(async () => {
  // 等待后端就绪（最多等 10 秒）
  const waitForBackend = () => new Promise<void>((resolve) => {
    if (appStore.backendStatus === 'ready') return resolve()
    const unwatch = watch(() => appStore.backendStatus, (s) => {
      if (s === 'ready') { unwatch(); resolve() }
    })
    setTimeout(() => { unwatch(); resolve() }, 10000)
  })
  await waitForBackend()
  await chatStore.fetchModels()
  await chatStore.fetchConversations()
  await chatStore.fetchWorkspaces()
  document.addEventListener('click', handleClickOutside)
})

onUnmounted(() => {
  document.removeEventListener('click', handleClickOutside)
})

function handleClickOutside() {
  showWorkspaceMenu.value = false
}

function handleNavigate(page: string) {
  activePage.value = page
  showWorkspaceMenu.value = false
}

function handleNewChat() {
  activePage.value = 'home'
  chatStore.currentConversationId = null
  chatStore.messages = []
}

async function handleSwitchConversation(id: string) {
  activePage.value = 'home'
  await chatStore.switchConversation(id)
}

async function handleSwitchConversationFromPage(id: string) {
  activePage.value = 'home'
  await chatStore.switchConversation(id)
}

async function handleDeleteConversation(id: string) {
  await chatStore.deleteConversation(id)
}

async function handleUpdateTitle(id: string, title: string) {
  await chatStore.updateConversationTitle(id, title)
}

async function handleSend(content: string, _skillIds: string[] = []) {
  await chatStore.sendMessage(content, _skillIds)
}

function handleOpenWorkspaceDropdown() {
  showWorkspaceMenu.value = !showWorkspaceMenu.value
}

async function handleSelectWorkspace(id: string) {
  await chatStore.selectWorkspace(id)
  showWorkspaceMenu.value = false
}

async function handleAddWorkspace() {
  showWorkspaceMenu.value = false
  try {
    const path = await window.electronAPI?.fsSelectFolder()
    if (path) {
      await chatStore.addWorkspace(path)
    }
  } catch (e) {
    console.error('选择文件夹失败:', e)
  }
}
</script>

<style scoped>
.work-view {
  display: flex;
  flex: 1;
  overflow: hidden;
  background: #111111;
  position: relative;
}

.work-main {
  flex: 1;
  display: flex;
  flex-direction: column;
  overflow: hidden;
  align-items: center;
}

.work-hero {
  flex: 1;
  display: flex;
  align-items: center;
  justify-content: center;
  width: 100%;
  padding: 40px 24px;
}

.hero-content {
  width: 100%;
  max-width: 760px;
  display: flex;
  flex-direction: column;
  align-items: center;
}

.hero-title {
  font-size: 22px;
  font-weight: 400;
  color: var(--text-primary);
  margin: 0 0 20px 0;
}

.hero-input-wrapper {
  width: 100%;
}

.backend-hint {
  margin-top: 16px;
  font-size: 12px;
  color: var(--text-tertiary);
  display: flex;
  align-items: center;
  gap: 6px;
}

.backend-hint.ready { color: var(--accent-green); }
.backend-hint.error { color: var(--accent-red); }

.dot {
  width: 6px;
  height: 6px;
  border-radius: 50%;
  display: inline-block;
}

.dot.green { background: var(--accent-green); }
.dot.red { background: var(--accent-red); }

.spinner {
  width: 12px;
  height: 12px;
  border: 2px solid var(--bg-elevated);
  border-top-color: var(--accent-blue);
  border-radius: 50%;
  animation: spin 0.8s linear infinite;
}

@keyframes spin {
  to { transform: rotate(360deg); }
}

.chat-input-container {
  width: 100%;
  max-width: 760px;
  padding: 12px 24px 24px;
  flex-shrink: 0;
}

.workspace-menu {
  position: absolute;
  bottom: 80px;
  left: 244px;
  background: var(--bg-elevated);
  border: 1px solid var(--border-default);
  border-radius: var(--radius-md);
  box-shadow: var(--shadow-lg);
  min-width: 200px;
  padding: 4px;
  z-index: 200;
}

.workspace-menu-item {
  width: 100%;
  height: 30px;
  padding: 0 12px;
  display: flex;
  align-items: center;
  gap: 8px;
  border: none;
  background: transparent;
  color: var(--text-primary);
  cursor: pointer;
  border-radius: var(--radius-sm);
  font-size: 13px;
  font-family: var(--font-sans);
  text-align: left;
  transition: all var(--transition-fast);
}

.workspace-menu-item:hover {
  background: var(--bg-hover);
  color: var(--text-primary);
}

.workspace-menu-item.active {
  color: #ffffff;
  background: var(--bg-active);
}

.workspace-menu-divider {
  height: 1px;
  background: var(--border-default);
  margin: 4px 0;
}

.workspace-menu-item.add-item svg {
  width: 14px;
  height: 14px;
}

.workspace-menu-item.add-item {
  color: var(--accent-blue);
}
</style>

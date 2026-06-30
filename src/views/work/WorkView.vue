<template>
  <div class="work-view">
    <!-- 侧边栏 -->
    <WorkSidebar
      :active-page="activePage"
      :conversations="chatStore.conversations"
      :current-id="chatStore.currentConversationId"
      :workspaces="chatStore.workspaces"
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
                :current-workspace="chatStore.currentWorkspace"
                @send="handleSend"
                @abort="chatStore.abortStream()"
                @update:selected-model-id="chatStore.selectedModelId = $event"
                @select-workspace="handleSelectWorkspace"
              />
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
              :current-workspace="chatStore.currentWorkspace"
              @send="handleSend"
              @abort="chatStore.abortStream()"
              @update:selected-model-id="chatStore.selectedModelId = $event"
              @select-workspace="handleSelectWorkspace"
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
  </div>
</template>

<script setup lang="ts">
import { ref, onMounted, watch } from 'vue'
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

const activePage = ref<string>('home')

// 初始化定时任务调度器
useScheduler()

onMounted(async () => {
  // 等待后端就绪（最多等 10 秒）
  const waitForBackend = () => new Promise<void>((resolve) => {
    if (appStore.backendStatus === 'ready') return resolve()
    const stop = watch(() => appStore.backendStatus, (s) => {
      if (s === 'ready') { stop(); resolve() }
    })
    setTimeout(() => { stop(); resolve() }, 10000)
  })
  await waitForBackend()
  await chatStore.fetchModels()
  await chatStore.fetchConversations()
  await chatStore.fetchWorkspaces()
})

function handleNavigate(page: string) {
  activePage.value = page
}

function handleNewChat() {
  activePage.value = 'home'
  chatStore.currentConversationId = null
  chatStore.messages = []
  // 新建任务时清空工作目录，让用户从"无目录"开始（后续选目录则创建工作目录对话，否则创建普通对话）
  chatStore.currentWorkspace = null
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

async function handleSelectWorkspace(id: string) {
  await chatStore.selectWorkspace(id)
}
</script>

<style scoped>
.work-view {
  display: flex;
  flex: 1;
  overflow: hidden;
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

.chat-input-container {
  width: 100%;
  max-width: 760px;
  padding: 12px 24px 24px;
  flex-shrink: 0;
}
</style>

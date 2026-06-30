<template>
  <div class="app">
    <TitleBar />
    <div class="main">
      <keep-alive>
        <component :is="currentView" />
      </keep-alive>
    </div>
    <ToastContainer />
  </div>
</template>

<script setup lang="ts">
import { computed, onMounted, onUnmounted, type Component } from 'vue'
import { useAppStore } from './stores/app'
import TitleBar from './layouts/TitleBar.vue'
import ToastContainer from './components/common/ToastContainer.vue'
import WorkView from './views/work/WorkView.vue'
import IdeView from './views/ide/IdeView.vue'
import SshView from './views/ssh/SshView.vue'

const appStore = useAppStore()
const currentMode = computed(() => appStore.currentMode)

const viewMap: Record<string, Component> = {
  work: WorkView,
  ide: IdeView,
  ssh: SshView,
}
const currentView = computed(() => viewMap[currentMode.value] || WorkView)

// 键盘快捷键 Ctrl+1/2/3 切换模式
function handleKeydown(e: KeyboardEvent) {
  if (e.ctrlKey) {
    if (e.key === '1') { e.preventDefault(); appStore.setMode('work') }
    if (e.key === '2') { e.preventDefault(); appStore.setMode('ide') }
    if (e.key === '3') { e.preventDefault(); appStore.setMode('ssh') }
  }
}

onMounted(() => {
  window.addEventListener('keydown', handleKeydown)
})

onUnmounted(() => {
  window.removeEventListener('keydown', handleKeydown)
})
</script>

<style scoped>
.app {
  display: flex;
  flex-direction: column;
  height: 100vh;
  overflow: hidden;
}

.main {
  flex: 1;
  display: flex;
  overflow: hidden;
  position: relative;
}
</style>

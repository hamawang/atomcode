<template>
  <div class="titlebar" @dblclick="toggleMaximize">
    <!-- 模式标签 -->
    <div class="titlebar-tabs">
      <button
        v-for="tab in tabs"
        :key="tab.mode"
        class="mode-tab"
        :class="{ active: currentMode === tab.mode }"
        :data-mode="tab.mode"
        @click="appStore.setMode(tab.mode)"
      >
        <component :is="tab.icon" />
        {{ tab.label }}
      </button>
    </div>
    <div class="titlebar-drag"></div>
    <!-- 窗口控制 -->
    <div class="titlebar-right">
      <button class="win-btn" @click="minimize" title="最小化">
        <svg width="12" height="12" viewBox="0 0 12 12"><line x1="1" y1="6" x2="11" y2="6" stroke="currentColor" stroke-width="1.2"/></svg>
      </button>
      <button class="win-btn" @click="toggleMaximize" title="最大化">
        <svg width="12" height="12" viewBox="0 0 12 12"><rect x="1.5" y="1.5" width="9" height="9" rx="1" fill="none" stroke="currentColor" stroke-width="1.2"/></svg>
      </button>
      <button class="win-btn close" @click="close" title="关闭">
        <svg width="12" height="12" viewBox="0 0 12 12"><line x1="2" y1="2" x2="10" y2="10" stroke="currentColor" stroke-width="1.2"/><line x1="10" y1="2" x2="2" y2="10" stroke="currentColor" stroke-width="1.2"/></svg>
      </button>
    </div>
  </div>
</template>

<script setup lang="ts">
import { computed, h, type FunctionalComponent } from 'vue'
import { useAppStore } from '@/stores/app'

const appStore = useAppStore()
const currentMode = computed(() => appStore.currentMode)

const api = window.electronAPI

async function minimize() { await api?.windowMinimize() }
async function toggleMaximize() { await api?.windowMaximize() }
async function close() { await api?.windowClose() }

// SVG icon components
const WorkIcon: FunctionalComponent = () =>
  h('svg', { viewBox: '0 0 24 24', fill: 'none', stroke: 'currentColor', 'stroke-width': '2', 'stroke-linecap': 'round', 'stroke-linejoin': 'round', width: '14', height: '14' }, [
    h('path', { d: 'M14.5 2H6a2 2 0 0 0-2 2v16a2 2 0 0 0 2 2h12a2 2 0 0 0 2-2V7.5L14.5 2z' }),
    h('polyline', { points: '14 2 14 8 20 8' }),
    h('line', { x1: '16', y1: '13', x2: '8', y2: '13' }),
    h('line', { x1: '16', y1: '17', x2: '8', y2: '17' }),
    h('line', { x1: '10', y1: '9', x2: '8', y2: '9' })
  ])

const IdeIcon: FunctionalComponent = () =>
  h('svg', { viewBox: '0 0 24 24', fill: 'none', stroke: 'currentColor', 'stroke-width': '2', 'stroke-linecap': 'round', 'stroke-linejoin': 'round', width: '14', height: '14' }, [
    h('polyline', { points: '16 18 22 12 16 6' }),
    h('polyline', { points: '8 6 2 12 8 18' })
  ])

const SshIcon: FunctionalComponent = () =>
  h('svg', { viewBox: '0 0 24 24', fill: 'none', stroke: 'currentColor', 'stroke-width': '2', 'stroke-linecap': 'round', 'stroke-linejoin': 'round', width: '14', height: '14' }, [
    h('rect', { x: '2', y: '4', width: '20', height: '16', rx: '2' }),
    h('path', { d: 'm6 8 4 4-4 4' }),
    h('line', { x1: '12', y1: '16', x2: '18', y2: '16' })
  ])

const tabs = [
  { mode: 'work' as const, label: 'Work', icon: WorkIcon },
  { mode: 'ide' as const, label: 'IDE', icon: IdeIcon },
  { mode: 'ssh' as const, label: 'SSH', icon: SshIcon }
]
</script>

<style scoped>
.titlebar {
  height: 32px;
  background: #000000;
  border-bottom: 1px solid #1a1a1a;
  display: flex;
  align-items: center;
  flex-shrink: 0;
  -webkit-app-region: drag;
  user-select: none;
  font-family: var(--font-sans);
}

.titlebar-tabs {
  width: 240px;
  display: flex;
  align-items: center;
  gap: 0;
  -webkit-app-region: no-drag;
  height: 100%;
  background: #000000;
  flex-shrink: 0;
}

.mode-tab {
  flex: 1;
  height: 100%;
  padding: 0;
  display: flex;
  align-items: center;
  justify-content: center;
  gap: 5px;
  border: none;
  background: transparent;
  color: #969696;
  cursor: pointer;
  font-size: 11px;
  font-weight: 400;
  font-family: var(--font-sans);
  transition: all var(--transition-fast);
  position: relative;
}

.mode-tab:hover {
  color: #cccccc;
  background: #1a1a1a;
}

.mode-tab.active {
  color: #ffffff;
  background: #111111;
}

.mode-tab.active::after {
  content: '';
  position: absolute;
  bottom: 0;
  left: 0;
  right: 0;
  height: 1px;
}

.mode-tab[data-mode="work"].active::after { background: #0078d4; }
.mode-tab[data-mode="ide"].active::after { background: #c586c0; }
.mode-tab[data-mode="ssh"].active::after { background: #4ec9b0; }

.titlebar-drag {
  flex: 1;
  height: 100%;
  background: #111111;
}

.titlebar-right {
  display: flex;
  align-items: center;
  gap: 0;
  height: 100%;
  background: #111111;
  -webkit-app-region: no-drag;
}

.win-btn {
  width: 46px;
  height: 100%;
  display: flex;
  align-items: center;
  justify-content: center;
  border: none;
  background: transparent;
  color: #cccccc;
  cursor: pointer;
  transition: background var(--transition-fast), color var(--transition-fast);
}

.win-btn:hover {
  background: #3e3e42;
  color: #ffffff;
}

.win-btn.close:hover {
  background: #e81123;
  color: #fff;
}
</style>

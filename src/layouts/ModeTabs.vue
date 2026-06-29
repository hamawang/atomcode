<template>
  <div class="tabbar">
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
</template>

<script setup lang="ts">
import { computed, h, type FunctionalComponent } from 'vue'
import { useAppStore } from '@/stores/app'

const appStore = useAppStore()
const currentMode = computed(() => appStore.currentMode)

// SVG icon components
const WorkIcon: FunctionalComponent = () =>
  h('svg', { viewBox: '0 0 24 24', fill: 'none', stroke: 'currentColor', 'stroke-width': '2', 'stroke-linecap': 'round', 'stroke-linejoin': 'round', width: '16', height: '16' }, [
    h('path', { d: 'M14.5 2H6a2 2 0 0 0-2 2v16a2 2 0 0 0 2 2h12a2 2 0 0 0 2-2V7.5L14.5 2z' }),
    h('polyline', { points: '14 2 14 8 20 8' }),
    h('line', { x1: '16', y1: '13', x2: '8', y2: '13' }),
    h('line', { x1: '16', y1: '17', x2: '8', y2: '17' }),
    h('line', { x1: '10', y1: '9', x2: '8', y2: '9' })
  ])

const IdeIcon: FunctionalComponent = () =>
  h('svg', { viewBox: '0 0 24 24', fill: 'none', stroke: 'currentColor', 'stroke-width': '2', 'stroke-linecap': 'round', 'stroke-linejoin': 'round', width: '16', height: '16' }, [
    h('polyline', { points: '16 18 22 12 16 6' }),
    h('polyline', { points: '8 6 2 12 8 18' })
  ])

const SshIcon: FunctionalComponent = () =>
  h('svg', { viewBox: '0 0 24 24', fill: 'none', stroke: 'currentColor', 'stroke-width': '2', 'stroke-linecap': 'round', 'stroke-linejoin': 'round', width: '16', height: '16' }, [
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
.tabbar {
  height: var(--tabbar-h);
  background: var(--bg-surface);
  border-bottom: 1px solid var(--border-default);
  display: flex;
  align-items: center;
  padding: 0 16px;
  gap: 4px;
  flex-shrink: 0;
}

.mode-tab {
  height: 32px;
  padding: 0 20px;
  display: flex;
  align-items: center;
  gap: 7px;
  border: none;
  background: transparent;
  color: var(--text-secondary);
  cursor: pointer;
  border-radius: var(--radius-md);
  font-size: 13px;
  font-weight: 500;
  transition: all var(--transition-fast);
  position: relative;
}

.mode-tab:hover {
  color: var(--text-primary);
  background: var(--bg-hover);
}

.mode-tab.active {
  color: var(--text-primary);
  background: var(--bg-elevated);
  box-shadow: var(--shadow-sm);
}

.mode-tab.active::after {
  content: '';
  position: absolute;
  bottom: -7px;
  left: 50%;
  transform: translateX(-50%);
  width: 24px;
  height: 2px;
  border-radius: 1px;
}

.mode-tab[data-mode="work"].active::after { background: var(--accent-blue); }
.mode-tab[data-mode="ide"].active::after { background: var(--accent-purple); }
.mode-tab[data-mode="ssh"].active::after { background: var(--accent-green); }
</style>

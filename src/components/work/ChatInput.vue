<template>
  <div class="chat-input-container">
    <!-- 已选技能标签 -->
    <div v-if="selectedSkillIds.length > 0" class="selected-skills">
      <span v-for="id in selectedSkillIds" :key="id" class="skill-tag">
        {{ getSkillName(id) }}
        <button class="skill-tag-remove" @click="removeSkill(id)">&times;</button>
      </span>
    </div>

    <div class="input-card">
      <textarea
        ref="textareaRef"
        v-model="inputText"
        class="chat-textarea"
        rows="1"
        placeholder="帮你整理论文综述、编写 PPT、分析 Excel 等日常工作，输出专业级工作成果。"
        :disabled="streaming"
        @keydown="handleKeydown"
        @input="autoResize"
      ></textarea>
      <div class="input-toolbar">
        <div class="toolbar-left">
          <button class="toolbar-btn" title="附件">
            <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8">
              <path d="M21.44 11.05l-9.19 9.19a6 6 0 0 1-8.49-8.49l9.19-9.19a4 4 0 0 1 5.66 5.66l-9.2 9.19a2 2 0 0 1-2.83-2.83l8.49-8.48"/>
            </svg>
          </button>
          <!-- 技能选择器 -->
          <div class="skill-selector-wrap" @click.stop="showSkillMenu = !showSkillMenu">
            <button class="toolbar-btn skill-btn" :class="{ active: selectedSkillIds.length > 0 }" title="技能">
              <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8">
                <path d="M4 19.5A2.5 2.5 0 0 1 6.5 17H20"/>
                <path d="M6.5 2H20v20H6.5A2.5 2.5 0 0 1 4 19.5v-15A2.5 2.5 0 0 1 6.5 2z"/>
              </svg>
              <span v-if="selectedSkillIds.length > 0" class="skill-count">{{ selectedSkillIds.length }}</span>
            </button>
            <div v-if="showSkillMenu" class="skill-menu">
              <div v-if="enabledSkills.length === 0" class="skill-menu-empty">暂无已启用的技能</div>
              <label
                v-for="skill in enabledSkills"
                :key="skill.id"
                class="skill-menu-item"
                :class="{ active: selectedSkillIds.includes(skill.id) }"
              >
                <input
                  type="checkbox"
                  :checked="selectedSkillIds.includes(skill.id)"
                  @change="toggleSkill(skill.id)"
                />
                <span class="skill-menu-icon">{{ skill.icon }}</span>
                <span class="skill-menu-name">{{ skill.name }}</span>
              </label>
            </div>
          </div>
        </div>
        <div class="toolbar-right">
          <div class="model-selector-wrap" @click.stop="showModelMenu = !showModelMenu">
            <button class="toolbar-btn model-btn">
              {{ selectedModel?.name || '选择模型' }}
              <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2"><polyline points="6 9 12 15 18 9"/></svg>
            </button>
            <div v-if="showModelMenu" class="model-menu">
              <div
                v-for="model in models"
                :key="model.id"
                class="model-menu-item"
                :class="{ active: model.id === selectedModelId }"
                @click="selectModel(model.id)"
              >
                {{ model.name }}
              </div>
            </div>
          </div>
          <button
            v-if="!streaming"
            class="send-btn"
            :disabled="!inputText.trim() || models.length === 0"
            @click="handleSend"
            title="发送"
          >
            <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2">
              <line x1="12" y1="19" x2="12" y2="5"/>
              <polyline points="5 12 12 5 19 12"/>
            </svg>
          </button>
          <button v-else class="abort-btn" @click="$emit('abort')" title="中止">
            <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2"><rect x="6" y="6" width="12" height="12" rx="2"/></svg>
          </button>
        </div>
      </div>
    </div>

    <div class="workspace-bar">
      <button class="workspace-dropdown" @click="$emit('open-workspace')">
        <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8">
          <rect x="2" y="3" width="20" height="14" rx="2" ry="2"/>
          <line x1="8" y1="21" x2="16" y2="21"/>
          <line x1="12" y1="17" x2="12" y2="21"/>
        </svg>
        <span>本地</span>
        <svg class="chevron" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2"><polyline points="6 9 12 15 18 9"/></svg>
      </button>
      <button class="workspace-dropdown folder-dropdown" @click="$emit('add-workspace')">
        <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8">
          <path d="M22 19a2 2 0 0 1-2 2H4a2 2 0 0 1-2-2V5a2 2 0 0 1 2-2h5l2 3h9a2 2 0 0 1 2 2z"/>
          <line x1="12" y1="11" x2="12" y2="17"/>
          <line x1="9" y1="14" x2="15" y2="14"/>
        </svg>
        <span v-if="currentWorkspace">{{ currentWorkspace.name }}</span>
        <span v-else class="folder-placeholder">选择文件夹（可选）</span>
        <svg class="chevron" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2"><polyline points="6 9 12 15 18 9"/></svg>
      </button>
    </div>
  </div>
</template>

<script setup lang="ts">
import { ref, computed, onMounted, onUnmounted } from 'vue'
import type { ModelConfig, Workspace } from '@/api/client'
import { useSkillStore } from '@/stores/skills'

const props = defineProps<{
  streaming: boolean
  models: ModelConfig[]
  selectedModelId: string
  selectedModel: ModelConfig | undefined
  currentWorkspace: Workspace | null
}>()

const emit = defineEmits<{
  send: [content: string, skillIds: string[]]
  abort: []
  'update:selectedModelId': [id: string]
  'open-workspace': []
  'add-workspace': []
}>()

const skillStore = useSkillStore()
const inputText = ref('')
const textareaRef = ref<HTMLTextAreaElement | null>(null)
const showModelMenu = ref(false)
const showSkillMenu = ref(false)
const selectedSkillIds = ref<string[]>([])

const enabledSkills = computed(() => skillStore.enabledSkills)

function getSkillName(id: string): string {
  return skillStore.skills.find(s => s.id === id)?.name || id
}

function toggleSkill(id: string) {
  const idx = selectedSkillIds.value.indexOf(id)
  if (idx === -1) {
    selectedSkillIds.value.push(id)
  } else {
    selectedSkillIds.value.splice(idx, 1)
  }
}

function removeSkill(id: string) {
  selectedSkillIds.value = selectedSkillIds.value.filter(sid => sid !== id)
}

function handleKeydown(e: KeyboardEvent) {
  if (e.key === 'Enter' && !e.shiftKey) {
    e.preventDefault()
    handleSend()
  }
}

function handleSend() {
  const text = inputText.value.trim()
  if (!text || props.streaming) return
  emit('send', text, [...selectedSkillIds.value])
  inputText.value = ''
  selectedSkillIds.value = []
  if (textareaRef.value) {
    textareaRef.value.style.height = 'auto'
  }
}

function autoResize() {
  const el = textareaRef.value
  if (el) {
    el.style.height = 'auto'
    el.style.height = Math.min(el.scrollHeight, 140) + 'px'
  }
}

function selectModel(id: string) {
  emit('update:selectedModelId', id)
  showModelMenu.value = false
}

function handleClickOutside(e: MouseEvent) {
  if (showModelMenu.value) {
    showModelMenu.value = false
  }
}

onMounted(() => {
  document.addEventListener('click', handleClickOutside)
})

onUnmounted(() => {
  document.removeEventListener('click', handleClickOutside)
})
</script>

<style scoped>
.chat-input-container {
  width: 100%;
}

.input-card {
  background: #1a1a1a;
  border: 1px solid #2a2a2a;
  border-radius: var(--radius-lg) var(--radius-lg) 0 0;
  padding: 10px 12px 6px;
  transition: border-color var(--transition-fast);
}

.input-card:focus-within {
  border-color: #3a3a3a;
}

.chat-textarea {
  width: 100%;
  border: none;
  background: transparent;
  color: var(--text-primary);
  font-size: 13px;
  font-family: var(--font-sans);
  resize: none;
  outline: none;
  min-height: 20px;
  max-height: 140px;
  line-height: 1.45;
  margin-bottom: 4px;
}

.chat-textarea::placeholder {
  color: var(--text-tertiary);
}

.chat-textarea:disabled {
  opacity: 0.6;
}

.input-toolbar {
  display: flex;
  align-items: center;
  justify-content: space-between;
}

.toolbar-left, .toolbar-right {
  display: flex;
  align-items: center;
  gap: 2px;
}

.toolbar-btn {
  height: 24px;
  padding: 0 6px;
  display: flex;
  align-items: center;
  gap: 4px;
  border: none;
  background: transparent;
  color: var(--text-secondary);
  cursor: pointer;
  border-radius: var(--radius-sm);
  font-size: 12px;
  font-family: var(--font-sans);
  transition: all var(--transition-fast);
}

.toolbar-btn:hover {
  background: var(--bg-hover);
  color: var(--text-primary);
}

.toolbar-btn svg {
  width: 15px;
  height: 15px;
}

.toolbar-btn.model-btn svg.chevron {
  width: 11px;
  height: 11px;
}

.toolbar-divider {
  width: 1px;
  height: 14px;
  background: var(--border-default);
  margin: 0 6px;
}

.toolbar-label {
  height: 28px;
  padding: 0 8px;
  display: flex;
  align-items: center;
  gap: 5px;
  border: none;
  background: transparent;
  color: var(--text-secondary);
  font-size: 12px;
  font-family: var(--font-sans);
}

.toolbar-label svg {
  width: 13px;
  height: 13px;
}

.model-selector-wrap {
  position: relative;
}

.model-btn svg:last-child {
  width: 11px;
  height: 11px;
}

.model-menu {
  position: absolute;
  bottom: 100%;
  right: 0;
  margin-bottom: 6px;
  background: #1a1a1a;
  border: 1px solid #2a2a2a;
  border-radius: var(--radius-md);
  box-shadow: 0 8px 24px rgba(0,0,0,0.6);
  min-width: 160px;
  padding: 4px;
  z-index: 100;
}

.model-menu-item {
  height: 28px;
  padding: 0 10px;
  display: flex;
  align-items: center;
  border-radius: var(--radius-sm);
  cursor: pointer;
  font-size: 13px;
  color: var(--text-secondary);
  transition: all var(--transition-fast);
}

.model-menu-item:hover {
  background: var(--bg-hover);
  color: var(--text-primary);
}

.model-menu-item.active {
  color: #ffffff;
  background: var(--bg-active);
}

.send-btn {
  width: 24px;
  height: 24px;
  display: flex;
  align-items: center;
  justify-content: center;
  border: none;
  border-radius: var(--radius-sm);
  background: var(--accent-blue);
  color: #fff;
  cursor: pointer;
  transition: all var(--transition-fast);
  margin-left: 4px;
}

.send-btn:hover:not(:disabled) {
  background: #1a8ad8;
}

.send-btn:disabled {
  opacity: 0.4;
  cursor: not-allowed;
  background: var(--border-default);
}

.send-btn svg {
  width: 14px;
  height: 14px;
}

.abort-btn {
  width: 24px;
  height: 24px;
  display: flex;
  align-items: center;
  justify-content: center;
  border: none;
  border-radius: var(--radius-sm);
  background: rgba(244, 135, 113, 0.15);
  color: var(--accent-red);
  cursor: pointer;
  transition: all var(--transition-fast);
  margin-left: 4px;
}

.abort-btn:hover {
  background: rgba(244, 135, 113, 0.25);
}

.abort-btn svg {
  width: 12px;
  height: 12px;
}

.workspace-bar {
  background: #151515;
  border: 1px solid #2a2a2a;
  border-top: none;
  border-radius: 0 0 var(--radius-lg) var(--radius-lg);
  padding: 4px 8px;
  display: flex;
  align-items: center;
  gap: 4px;
}

.workspace-dropdown {
  height: 22px;
  padding: 0 6px;
  display: flex;
  align-items: center;
  gap: 5px;
  border: none;
  background: transparent;
  color: var(--text-primary);
  cursor: pointer;
  border-radius: var(--radius-sm);
  font-size: 11px;
  font-family: var(--font-sans);
  transition: all var(--transition-fast);
}

.workspace-dropdown:hover {
  background: var(--bg-hover);
}

.workspace-dropdown svg {
  width: 13px;
  height: 13px;
}

.workspace-dropdown .chevron {
  width: 11px;
  height: 11px;
  margin-left: 2px;
  color: var(--text-tertiary);
}

.folder-placeholder {
  color: var(--text-tertiary);
}

/* Selected Skills Tags */
.selected-skills {
  display: flex;
  gap: 6px;
  padding: 6px 12px 0;
  flex-wrap: wrap;
}

.skill-tag {
  display: inline-flex;
  align-items: center;
  gap: 4px;
  padding: 2px 8px;
  background: rgba(99, 102, 241, 0.15);
  color: #818CF8;
  border-radius: 4px;
  font-size: 11px;
}

.skill-tag-remove {
  background: none;
  border: none;
  color: #818CF8;
  cursor: pointer;
  font-size: 14px;
  padding: 0 0 0 2px;
  line-height: 1;
  opacity: 0.7;
}

.skill-tag-remove:hover { opacity: 1; }

/* Skill Selector */
.skill-selector-wrap {
  position: relative;
}

.skill-btn {
  position: relative;
}

.skill-btn.active {
  color: #818CF8;
}

.skill-count {
  position: absolute;
  top: -4px;
  right: -6px;
  background: #818CF8;
  color: #fff;
  font-size: 9px;
  width: 14px;
  height: 14px;
  border-radius: 50%;
  display: flex;
  align-items: center;
  justify-content: center;
  font-weight: 600;
}

.skill-menu {
  position: absolute;
  bottom: 100%;
  left: 0;
  margin-bottom: 6px;
  background: #1a1a1a;
  border: 1px solid #2a2a2a;
  border-radius: var(--radius-md);
  box-shadow: 0 8px 24px rgba(0,0,0,0.6);
  min-width: 200px;
  max-height: 240px;
  overflow-y: auto;
  padding: 4px;
  z-index: 100;
}

.skill-menu-empty {
  padding: 12px;
  text-align: center;
  color: #606060;
  font-size: 12px;
}

.skill-menu-item {
  display: flex;
  align-items: center;
  gap: 8px;
  padding: 6px 10px;
  border-radius: var(--radius-sm);
  cursor: pointer;
  font-size: 13px;
  color: var(--text-secondary);
  transition: all var(--transition-fast);
}

.skill-menu-item:hover {
  background: var(--bg-hover);
  color: var(--text-primary);
}

.skill-menu-item.active {
  color: #818CF8;
  background: rgba(99, 102, 241, 0.1);
}

.skill-menu-item input[type="checkbox"] {
  width: 14px;
  height: 14px;
  accent-color: #818CF8;
  flex-shrink: 0;
}

.skill-menu-icon {
  font-size: 16px;
  flex-shrink: 0;
}

.skill-menu-name {
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}
</style>

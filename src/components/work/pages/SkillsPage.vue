<template>
  <div class="skills-page">
    <div class="page-header">
      <div>
        <h1 class="page-title">技能中心</h1>
        <p class="page-desc">发现并管理您的 AI 技能</p>
      </div>
      <div class="header-actions">
        <button class="btn-secondary" @click="openInstallDialog">
          <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" width="14" height="14">
            <path d="M21 15v4a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2v-4"/><polyline points="17 8 12 3 7 8"/><line x1="12" y1="3" x2="12" y2="15"/>
          </svg>
          上传技能包
        </button>
        <button class="btn-primary" @click="openCreateDialog">
          <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" width="14" height="14"><line x1="12" y1="5" x2="12" y2="19"/><line x1="5" y1="12" x2="19" y2="12"/></svg>
          新建技能
        </button>
      </div>
    </div>

    <div class="page-tabs">
      <button class="tab-btn" :class="{ active: activeTab === 'market' }" @click="activeTab = 'market'">
        技能市场
      </button>
      <button class="tab-btn" :class="{ active: activeTab === 'mine' }" @click="activeTab = 'mine'">
        我的技能 <span class="count-badge">{{ skillStore.marketSkills.length }}</span>
      </button>
      <button class="tab-btn" :class="{ active: activeTab === 'custom' }" @click="activeTab = 'custom'">
        自定义 <span class="count-badge">{{ skillStore.customSkills.length }}</span>
      </button>
      <div class="search-box">
        <svg class="search-icon" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2">
          <circle cx="11" cy="11" r="8"/><line x1="21" y1="21" x2="16.65" y2="16.65"/>
        </svg>
        <input v-model="searchQuery" type="text" placeholder="搜索技能..." />
      </div>
    </div>

    <div v-if="activeTab === 'market'" class="category-tabs">
      <button
        v-for="cat in skillStore.categories"
        :key="cat"
        class="category-btn"
        :class="{ active: selectedCategory === cat }"
        @click="selectedCategory = cat"
      >{{ cat }}</button>
    </div>

    <div class="skills-grid">
      <div v-for="skill in filteredSkills" :key="skill.id" class="skill-card">
        <div class="skill-header">
          <div class="skill-icon-wrap" :style="{ background: iconColor(skill.icon) }">
            <span class="skill-icon-text">{{ skill.icon }}</span>
          </div>
          <div class="skill-toggle">
            <button
              class="toggle-btn"
              :class="{ on: skill.enabled }"
              @click="skillStore.toggleSkill(skill.id)"
            >
              <span class="toggle-dot"></span>
            </button>
          </div>
        </div>
        <div class="skill-name">{{ skill.name }}</div>
        <div class="skill-desc">{{ skill.description }}</div>
        <div class="skill-tags">
          <span class="skill-tag">{{ skill.category }}</span>
          <span class="skill-tag version">v{{ skill.version }}</span>
          <span v-for="w in skill.triggerWords.slice(0, 3)" :key="w" class="skill-tag trigger">{{ w }}</span>
        </div>
        <div class="skill-actions">
          <button class="skill-action-btn" @click="openDetailDialog(skill)">详情</button>
          <button class="skill-action-btn" @click="openEditDialog(skill)">编辑</button>
          <button class="skill-action-btn export" @click="handleExport(skill.id)">导出</button>
          <button class="skill-action-btn danger" @click="confirmDelete(skill.id)">删除</button>
        </div>
      </div>

      <div v-if="filteredSkills.length === 0" class="empty-state">
        <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.5" width="48" height="48">
          <path d="M4 19.5A2.5 2.5 0 0 1 6.5 17H20"/><path d="M6.5 2H20v20H6.5A2.5 2.5 0 0 1 4 19.5v-15A2.5 2.5 0 0 1 6.5 2z"/>
        </svg>
        <p>{{ searchQuery ? '没有匹配的技能' : '暂无技能，点击"新建技能"开始' }}</p>
      </div>
    </div>

    <!-- 新建/编辑弹窗 -->
    <Teleport to="body">
      <div v-if="showDialog" class="modal-overlay" @click.self="closeDialog">
        <div class="modal-dialog">
          <div class="modal-header">
            <h3>{{ editingSkill ? '编辑技能' : '新建技能' }}</h3>
            <button class="modal-close" @click="closeDialog">&times;</button>
          </div>
          <div class="modal-body">
            <div class="form-row">
              <label>名称</label>
              <input v-model="form.name" class="form-input" placeholder="技能名称" />
            </div>
            <div class="form-row">
              <label>图标</label>
              <input v-model="form.icon" class="form-input" placeholder="emoji 图标" style="width: 80px" />
            </div>
            <div class="form-row">
              <label>描述</label>
              <input v-model="form.description" class="form-input" placeholder="简短描述" />
            </div>
            <div class="form-row">
              <label>分类</label>
              <select v-model="form.category" class="form-input">
                <option>开发工具</option>
                <option>数据分析</option>
                <option>界面设计</option>
                <option>内容创作</option>
                <option>效率提升</option>
              </select>
            </div>
            <div class="form-row">
              <label>触发词 <span class="form-hint">（逗号分隔，用于自动匹配）</span></label>
              <input v-model="form.triggerWordsStr" class="form-input" placeholder="git, commit, 提交" />
            </div>
            <div class="form-row">
              <label>技能内容 <span class="form-hint">（Markdown 指令，将作为 system prompt 注入）</span></label>
              <textarea v-model="form.content" class="form-textarea" rows="10" placeholder="输入技能的详细指令内容..."></textarea>
            </div>
          </div>
          <div class="modal-footer">
            <button class="btn-secondary" @click="closeDialog">取消</button>
            <button class="btn-primary" @click="saveSkill" :disabled="!form.name.trim()">保存</button>
          </div>
        </div>
      </div>
    </Teleport>

    <!-- 安装技能包对话框 -->
    <InstallSkillDialog
      :visible="showInstallDialog"
      @close="showInstallDialog = false"
      @installed="onInstalled"
    />

    <!-- 技能详情弹窗 -->
    <Teleport to="body">
      <div v-if="showDetailDialog" class="modal-overlay" @click.self="showDetailDialog = false">
        <div class="modal-dialog detail-dialog">
          <div class="modal-header">
            <h3>{{ detailSkill?.icon }} {{ detailSkill?.name }}</h3>
            <button class="modal-close" @click="showDetailDialog = false">&times;</button>
          </div>
          <div class="modal-body">
            <div class="detail-meta">
              <div class="detail-row"><span class="detail-label">Slug</span><span class="detail-value">{{ detailSkill?.slug }}</span></div>
              <div class="detail-row"><span class="detail-label">版本</span><span class="detail-value">v{{ detailSkill?.version }}</span></div>
              <div class="detail-row"><span class="detail-label">分类</span><span class="detail-value">{{ detailSkill?.category }}</span></div>
              <div class="detail-row"><span class="detail-label">来源</span><span class="detail-value">{{ detailSkill?.source === 'custom' ? '自定义' : '安装' }}</span></div>
              <div class="detail-row"><span class="detail-label">状态</span><span class="detail-value">{{ detailSkill?.enabled ? '已启用' : '已禁用' }}</span></div>
              <div v-if="detailSkill?.triggerWords.length" class="detail-row"><span class="detail-label">触发词</span><span class="detail-value">{{ detailSkill?.triggerWords.join(', ') }}</span></div>
            </div>
            <div class="detail-desc">{{ detailSkill?.description }}</div>
            <div class="detail-content-title">技能内容</div>
            <pre class="detail-content">{{ detailSkill?.content || '（空）' }}</pre>
          </div>
          <div class="modal-footer">
            <button class="btn-secondary" @click="showDetailDialog = false">关闭</button>
            <button class="btn-primary" @click="handleExport(detailSkill!.id)">导出 ZIP</button>
          </div>
        </div>
      </div>
    </Teleport>
  </div>
</template>

<script setup lang="ts">
import { ref, computed } from 'vue'
import { useSkillStore, type Skill } from '@/stores/skills'
import { useToastStore } from '@/stores/toast'
import InstallSkillDialog from '../modals/InstallSkillDialog.vue'

const skillStore = useSkillStore()
const toast = useToastStore()

const activeTab = ref<'market' | 'mine' | 'custom'>('market')
const searchQuery = ref('')
const selectedCategory = ref('全部')
const showDialog = ref(false)
const showInstallDialog = ref(false)
const showDetailDialog = ref(false)
const detailSkill = ref<Skill | null>(null)
const editingSkill = ref<Skill | null>(null)

const form = ref({
  name: '',
  icon: '⚡',
  description: '',
  category: '开发工具',
  triggerWordsStr: '',
  content: '',
})

const filteredSkills = computed(() => {
  let list: Skill[]
  if (activeTab.value === 'market') {
    // 技能市场：展示全部（含 upload 来源）
    list = skillStore.skills
  } else if (activeTab.value === 'mine') {
    list = skillStore.marketSkills
  } else {
    list = skillStore.customSkills
  }

  if (selectedCategory.value !== '全部') {
    list = list.filter(s => s.category === selectedCategory.value)
  }

  const q = searchQuery.value.toLowerCase().trim()
  if (q) {
    list = list.filter(s =>
      s.name.toLowerCase().includes(q) ||
      s.description.toLowerCase().includes(q) ||
      s.triggerWords.some(w => w.toLowerCase().includes(q))
    )
  }

  return list
})

function iconColor(icon: string): string {
  const colors: Record<string, string> = {
    '🐱': '#24292f', '🚀': '#7C3AED', '🔍': '#0EA5E9', '📚': '#F59E0B',
    '⚡': '#6366F1', '🛠️': '#10B981', '📊': '#3B82F6', '✍': '#EC4899',
  }
  return colors[icon] || '#374151'
}

function openCreateDialog() {
  editingSkill.value = null
  form.value = { name: '', icon: '⚡', description: '', category: '开发工具', triggerWordsStr: '', content: '' }
  showDialog.value = true
}

function openInstallDialog() {
  showInstallDialog.value = true
}

function openDetailDialog(skill: Skill) {
  detailSkill.value = skill
  showDetailDialog.value = true
}

async function handleExport(id: string) {
  const result = await skillStore.exportSkill(id)
  if (result.success) {
    toast.success('技能已导出为 ZIP')
  } else {
    toast.error(result.error || '导出失败')
  }
}

function onInstalled(_skillId: string, overwritten: boolean) {
  // 安装成功后跳到「我的技能」Tab，让用户立即看到刚装的技能
  activeTab.value = 'mine'
  toast.success(overwritten ? '技能已更新（覆盖旧版本）' : '技能安装成功')
}

function openEditDialog(skill: Skill) {
  editingSkill.value = skill
  form.value = {
    name: skill.name,
    icon: skill.icon,
    description: skill.description,
    category: skill.category,
    triggerWordsStr: skill.triggerWords.join(', '),
    content: skill.content,
  }
  showDialog.value = true
}

function closeDialog() {
  showDialog.value = false
  editingSkill.value = null
}

function saveSkill() {
  const data = {
    name: form.value.name.trim(),
    slug: form.value.name.trim().toLowerCase().replace(/\s+/g, '-'),
    version: '1.0.0',
    description: form.value.description.trim(),
    category: form.value.category,
    triggerWords: form.value.triggerWordsStr.split(/[,，]/).map(w => w.trim()).filter(Boolean),
    content: form.value.content.trim(),
    icon: form.value.icon || '⚡',
    enabled: true,
    source: 'custom' as const,
    metadata: {},
  }

  if (editingSkill.value) {
    skillStore.updateSkill(editingSkill.value.id, data)
  } else {
    skillStore.addSkill(data)
  }
  closeDialog()
}

async function confirmDelete(id: string) {
  if (confirm('确定要删除这个技能吗？')) {
    await skillStore.deleteSkill(id)
    toast.success('技能已删除')
  }
}
</script>

<style scoped>
.skills-page {
  padding: 20px 32px;
  max-width: 1200px;
  margin: 0 auto;
  width: 100%;
  overflow-y: auto;
  height: 100%;
  background: transparent;
  color: var(--text-primary);
}

.page-header {
  display: flex;
  align-items: flex-start;
  justify-content: space-between;
  margin-bottom: 28px;
}

.header-actions {
  display: flex;
  gap: 8px;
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

.btn-primary {
  padding: 6px 14px;
  background: #fff;
  color: #000;
  border: none;
  border-radius: 6px;
  font-size: 13px;
  cursor: pointer;
  font-family: var(--font-sans);
  font-weight: 500;
  transition: all 0.15s;
  display: flex;
  align-items: center;
  gap: 6px;
}

.btn-primary:hover { background: #e0e0e0; }
.btn-primary:disabled { opacity: 0.5; cursor: not-allowed; }

.btn-secondary {
  padding: 6px 14px;
  background: transparent;
  color: #fff;
  border: 1px solid var(--border-default);
  border-radius: 6px;
  font-size: 13px;
  cursor: pointer;
  font-family: var(--font-sans);
  font-weight: 500;
  transition: all 0.15s;
}

.btn-secondary:hover { background: var(--bg-hover); }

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
  display: flex;
  align-items: center;
  gap: 6px;
  transition: color 0.15s;
}

.tab-btn:hover { color: #e0e0e0; }
.tab-btn.active { color: #fff; font-weight: 500; }
.tab-btn.active::after {
  content: '';
  position: absolute;
  bottom: -13px;
  left: 0;
  right: 0;
  height: 2px;
  background: #fff;
}

.count-badge {
  font-size: 12px;
  color: #808080;
  background: var(--bg-hover);
  padding: 1px 6px;
  border-radius: 8px;
}

.search-box {
  margin-left: auto;
  position: relative;
}

.search-icon {
  position: absolute;
  left: 10px;
  top: 50%;
  transform: translateY(-50%);
  width: 14px;
  height: 14px;
  color: #606060;
}

.search-box input {
  width: 240px;
  padding: 7px 12px 7px 32px;
  background: transparent;
  border: 1px solid var(--border-default);
  border-radius: 4px;
  color: #fff;
  font-size: 13px;
  outline: none;
  font-family: var(--font-sans);
  transition: border-color 0.15s;
}

.search-box input:focus { border-color: #5d5d5d; }
.search-box input::placeholder { color: #606060; }

.category-tabs {
  display: flex;
  gap: 8px;
  margin-bottom: 24px;
}

.category-btn {
  padding: 5px 12px;
  background: transparent;
  border: 1px solid var(--border-default);
  border-radius: 4px;
  color: #a0a0a0;
  font-size: 13px;
  cursor: pointer;
  font-family: var(--font-sans);
  transition: all 0.15s;
}

.category-btn:hover { border-color: #5d5d5d; color: #e0e0e0; }
.category-btn.active { background: var(--bg-hover); border-color: #4d4d4d; color: #fff; }

.skills-grid {
  display: grid;
  grid-template-columns: repeat(2, 1fr);
  gap: 12px;
}

.skill-card {
  padding: 16px;
  border: 1px solid var(--divider-secondary);
  border-radius: 8px;
  transition: all 0.15s;
}

.skill-card:hover { border-color: var(--border-default); background: var(--bg-hover); }

.skill-header {
  display: flex;
  align-items: center;
  justify-content: space-between;
  margin-bottom: 10px;
}

.skill-icon-wrap {
  width: 36px;
  height: 36px;
  border-radius: 8px;
  display: flex;
  align-items: center;
  justify-content: center;
}

.skill-icon-text {
  font-size: 18px;
}

.toggle-btn {
  width: 36px;
  height: 20px;
  border-radius: 10px;
  border: none;
  background: var(--bg-hover);
  cursor: pointer;
  position: relative;
  transition: background 0.2s;
  padding: 0;
}

.toggle-btn.on { background: #3fb950; }

.toggle-dot {
  position: absolute;
  top: 2px;
  left: 2px;
  width: 16px;
  height: 16px;
  border-radius: 50%;
  background: #fff;
  transition: transform 0.2s;
}

.toggle-btn.on .toggle-dot { transform: translateX(16px); }

.skill-name {
  font-size: 14px;
  font-weight: 500;
  color: #fff;
  margin-bottom: 4px;
}

.skill-desc {
  font-size: 12px;
  color: #808080;
  line-height: 1.5;
  margin-bottom: 10px;
  display: -webkit-box;
  -webkit-line-clamp: 2;
  -webkit-box-orient: vertical;
  overflow: hidden;
}

.skill-tags {
  display: flex;
  gap: 6px;
  flex-wrap: wrap;
  margin-bottom: 12px;
}

.skill-tag {
  font-size: 11px;
  padding: 2px 8px;
  border-radius: 3px;
  background: var(--bg-hover);
  color: #a0a0a0;
}

.skill-tag.trigger {
  background: rgba(99, 102, 241, 0.15);
  color: #818CF8;
}

.skill-actions {
  display: flex;
  gap: 8px;
}

.skill-action-btn {
  padding: 4px 12px;
  border: 1px solid var(--border-default);
  border-radius: 4px;
  background: transparent;
  color: #a0a0a0;
  font-size: 12px;
  cursor: pointer;
  font-family: var(--font-sans);
  transition: all 0.15s;
}

.skill-action-btn:hover { background: var(--bg-hover); color: #fff; }
.skill-action-btn.danger:hover { background: rgba(248, 81, 73, 0.15); color: #f85149; border-color: rgba(248, 81, 73, 0.3); }
.skill-action-btn.export:hover { background: rgba(59, 130, 246, 0.15); color: #3B82F6; border-color: rgba(59, 130, 246, 0.3); }

.skill-tag.version {
  background: rgba(59, 130, 246, 0.15);
  color: #3B82F6;
}

.empty-state {
  grid-column: 1 / -1;
  padding: 60px 20px;
  text-align: center;
  color: #606060;
}

.empty-state svg { margin-bottom: 12px; opacity: 0.5; }
.empty-state p { margin: 0; font-size: 13px; }

/* ── Modal ─── */
.modal-overlay {
  position: fixed;
  inset: 0;
  background: rgba(0, 0, 0, 0.6);
  backdrop-filter: blur(4px);
  display: flex;
  align-items: center;
  justify-content: center;
  z-index: 1000;
}

.modal-dialog {
  width: 560px;
  max-height: 80vh;
  border: 1px solid var(--border-default);
  border-radius: 12px;
  display: flex;
  flex-direction: column;
  overflow: hidden;
}

.modal-header {
  display: flex;
  align-items: center;
  justify-content: space-between;
  padding: 16px 20px;
  border-bottom: 1px solid var(--divider-secondary);
}

.modal-header h3 {
  margin: 0;
  font-size: 16px;
  color: #fff;
}

.modal-close {
  background: none;
  border: none;
  color: #808080;
  font-size: 20px;
  cursor: pointer;
  padding: 0 4px;
}

.modal-close:hover { color: #fff; }

.modal-body {
  padding: 20px;
  overflow-y: auto;
  flex: 1;
}

.form-row {
  margin-bottom: 16px;
}

.form-row label {
  display: block;
  font-size: 13px;
  color: #c0c0c0;
  margin-bottom: 6px;
  font-weight: 500;
}

.form-hint {
  font-weight: 400;
  color: #606060;
  font-size: 12px;
}

.form-input {
  width: 100%;
  padding: 8px 12px;
  background: var(--bg-hover);
  border: 1px solid var(--border-default);
  border-radius: 6px;
  color: #fff;
  font-size: 13px;
  outline: none;
  font-family: var(--font-sans);
  box-sizing: border-box;
  transition: border-color 0.15s;
}

.form-input:focus { border-color: #5d5d5d; }

.form-textarea {
  width: 100%;
  padding: 8px 12px;
  background: var(--bg-hover);
  border: 1px solid var(--border-default);
  border-radius: 6px;
  color: #fff;
  font-size: 13px;
  outline: none;
  font-family: var(--font-sans);
  resize: vertical;
  box-sizing: border-box;
  transition: border-color 0.15s;
}

.form-textarea:focus { border-color: #5d5d5d; }

/* Detail Dialog */
.detail-dialog {
  width: 640px;
}

.detail-meta {
  display: grid;
  grid-template-columns: auto 1fr;
  gap: 6px 16px;
  margin-bottom: 16px;
}

.detail-label {
  font-size: 12px;
  color: #808080;
  font-weight: 500;
}

.detail-value {
  font-size: 12px;
  color: #c0c0c0;
}

.detail-desc {
  font-size: 13px;
  color: #c0c0c0;
  line-height: 1.5;
  margin-bottom: 16px;
  padding: 10px 12px;
  background: var(--bg-hover);
  border-radius: 6px;
}

.detail-content-title {
  font-size: 12px;
  color: #808080;
  font-weight: 500;
  margin-bottom: 6px;
}

.detail-content {
  margin: 0;
  padding: 12px;
  border: 1px solid var(--divider-secondary);
  border-radius: 6px;
  color: #c0c0c0;
  font-size: 12px;
  line-height: 1.6;
  font-family: 'Consolas', 'Monaco', monospace;
  white-space: pre-wrap;
  word-break: break-word;
  max-height: 300px;
  overflow-y: auto;
}

.modal-footer {
  display: flex;
  justify-content: flex-end;
  gap: 8px;
  padding: 16px 20px;
  border-top: 1px solid var(--divider-secondary);
}
</style>

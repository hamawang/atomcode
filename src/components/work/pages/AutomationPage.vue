<template>
  <div class="automation-page">
    <div class="page-header">
      <div>
        <h1 class="page-title">定时任务</h1>
        <p class="page-desc">配置和管理自动化任务，让 AI 按计划执行工作流。</p>
      </div>
      <button class="btn-primary" @click="openCreateDialog">
        <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" width="14" height="14"><line x1="12" y1="5" x2="12" y2="19"/><line x1="5" y1="12" x2="19" y2="12"/></svg>
        新建任务
      </button>
    </div>

    <!-- 统计卡片 -->
    <div class="stats-row">
      <div class="stat-card">
        <div class="stat-value">{{ store.stats.total }}</div>
        <div class="stat-label">总任务</div>
      </div>
      <div class="stat-card active">
        <div class="stat-value">{{ store.stats.enabled }}</div>
        <div class="stat-label">运行中</div>
      </div>
      <div class="stat-card stopped">
        <div class="stat-value">{{ store.stats.stopped }}</div>
        <div class="stat-label">已停止</div>
      </div>
      <div class="stat-card failed">
        <div class="stat-value">{{ store.stats.recentFailed }}</div>
        <div class="stat-label">24h 失败</div>
      </div>
    </div>

    <div class="page-tabs">
      <button class="tab-btn" :class="{ active: activeTab === 'tasks' }" @click="activeTab = 'tasks'">
        已配置 <span class="count-badge">{{ store.tasks.length }}</span>
      </button>
      <button class="tab-btn" :class="{ active: activeTab === 'history' }" @click="activeTab = 'history'">
        执行历史
      </button>
      <button class="tab-btn" :class="{ active: activeTab === 'templates' }" @click="activeTab = 'templates'">
        任务模板
      </button>
    </div>

    <!-- 已配置任务 -->
    <div v-if="activeTab === 'tasks'" class="task-list">
      <div v-for="task in store.tasks" :key="task.id" class="task-card">
        <div class="task-card-header">
          <div class="task-name">{{ task.name }}</div>
          <button class="toggle-btn" :class="{ on: task.enabled }" @click="store.toggleTask(task.id)">
            <span class="toggle-dot"></span>
          </button>
        </div>
        <div class="task-desc">{{ task.description }}</div>
        <div class="task-meta">
          <code class="cron-code">{{ task.cron }}</code>
          <span class="task-time" v-if="task.nextRun">下次: {{ formatTime(task.nextRun) }}</span>
          <span class="task-time" v-if="task.lastRun">上次: {{ formatTime(task.lastRun) }}</span>
        </div>
        <div class="task-actions">
          <button class="action-btn" @click="openEditDialog(task)">编辑</button>
          <button class="action-btn" @click="runNow(task.id)">立即执行</button>
          <button class="action-btn danger" @click="confirmDelete(task.id)">删除</button>
        </div>
      </div>
      <div v-if="store.tasks.length === 0" class="empty-state">
        <p>暂无定时任务，点击"新建任务"开始</p>
      </div>
    </div>

    <!-- 执行历史 -->
    <div v-if="activeTab === 'history'" class="history-list">
      <div v-for="run in store.allHistory.slice(0, 50)" :key="run.id" class="history-item">
        <div class="history-status" :class="run.status">
          <span v-if="run.status === 'running'" class="spinner"></span>
          <span v-else-if="run.status === 'success'">&#10003;</span>
          <span v-else>&#10007;</span>
        </div>
        <div class="history-info">
          <div class="history-task">{{ run.taskName }}</div>
          <div class="history-result">{{ run.result || run.error || '-' }}</div>
        </div>
        <div class="history-time">
          <div>{{ formatTime(run.executed_at) }}</div>
          <div v-if="run.duration" class="history-duration">{{ run.duration }}ms</div>
        </div>
      </div>
      <div v-if="store.allHistory.length === 0" class="empty-state">
        <p>暂无执行记录</p>
      </div>
    </div>

    <!-- 任务模板 -->
    <div v-if="activeTab === 'templates'" class="templates-grid">
      <div v-for="t in templates" :key="t.id" class="template-card" @click="createFromTemplate(t)">
        <div class="template-icon">
          <div class="window-dots">
            <span class="dot red"></span>
            <span class="dot yellow"></span>
            <span class="dot green"></span>
          </div>
          <div class="template-symbol">{{ t.icon }}</div>
        </div>
        <div class="template-name">{{ t.name }}</div>
        <div class="template-desc">{{ t.desc }}</div>
      </div>
    </div>

    <!-- 新建/编辑弹窗 -->
    <Teleport to="body">
      <div v-if="showDialog" class="modal-overlay" @click.self="closeDialog">
        <div class="modal-dialog">
          <div class="modal-header">
            <h3>{{ editingTask ? '编辑任务' : '新建任务' }}</h3>
            <button class="modal-close" @click="closeDialog">&times;</button>
          </div>
          <div class="modal-body">
            <div class="form-row">
              <label>任务名称</label>
              <input v-model="form.name" class="form-input" placeholder="任务名称" />
            </div>
            <div class="form-row">
              <label>描述</label>
              <input v-model="form.description" class="form-input" placeholder="任务描述" />
            </div>
            <div class="form-row">
              <label>Cron 表达式</label>
              <div class="cron-input-row">
                <input v-model="form.cron" class="form-input cron-input" placeholder="0 9 * * *" />
              </div>
              <div class="cron-presets">
                <button v-for="p in cronPresets" :key="p.label" class="preset-btn" @click="form.cron = p.value">
                  {{ p.label }}
                </button>
              </div>
              <div v-if="nextRunPreview" class="cron-preview">下次执行: {{ nextRunPreview }}</div>
            </div>
            <div class="form-row">
              <label>提示词 <span class="form-hint">（到时间后发送给 AI 的内容）</span></label>
              <textarea v-model="form.prompt" class="form-textarea" rows="6" placeholder="输入要自动执行的提示词..."></textarea>
            </div>
            <div class="form-row">
              <label class="checkbox-label">
                <input type="checkbox" v-model="form.enabled" />
                启用任务
              </label>
            </div>
          </div>
          <div class="modal-footer">
            <button class="btn-secondary" @click="closeDialog">取消</button>
            <button class="btn-primary" @click="saveTask" :disabled="!form.name.trim() || !form.cron.trim()">保存</button>
          </div>
        </div>
      </div>
    </Teleport>
  </div>
</template>

<script setup lang="ts">
import { ref, computed, watch } from 'vue'
import { useAutomationStore, computeNextRun, type ScheduledTask } from '@/stores/automation'
import { useScheduler } from '@/composables/useScheduler'

const store = useAutomationStore()
const { executeTask } = useScheduler()

const activeTab = ref<'tasks' | 'history' | 'templates'>('tasks')
const showDialog = ref(false)
const editingTask = ref<ScheduledTask | null>(null)

const form = ref({
  name: '',
  description: '',
  cron: '',
  prompt: '',
  enabled: true,
})

const cronPresets = [
  { label: '每小时', value: '0 * * * *' },
  { label: '每天 9:00', value: '0 9 * * *' },
  { label: '每天 18:00', value: '0 18 * * *' },
  { label: '每周一 9:00', value: '0 9 * * 1' },
  { label: '每月1号 9:00', value: '0 9 1 * *' },
  { label: '每 30 分钟', value: '*/30 * * * *' },
]

const nextRunPreview = computed(() => {
  if (!form.value.cron.trim()) return ''
  const next = computeNextRun(form.value.cron)
  return next ? new Date(next).toLocaleString('zh-CN') : '无效表达式'
})

const templates = [
  { id: 1, name: '每日 AI 新闻简报', icon: 'AI', desc: '每天早上推送 AI 行业热点新闻摘要与趋势分析', cron: '0 9 * * *', prompt: '请搜索并总结今天 AI 行业的 5 条重要新闻，包括：标题、摘要、影响分析。按重要性排序。' },
  { id: 2, name: '品牌舆情监控周报', icon: '∞', desc: '每周自动抓取品牌在社交媒体和社区中的提及与评价，生成舆情摘要', cron: '0 9 * * 1', prompt: '请分析本周品牌在社交媒体上的舆情情况，包括正面/负面评价、热点话题、建议应对措施。' },
  { id: 3, name: '每周竞品动态追踪', icon: '⊕', desc: '定期追踪竞品的产品更新、社区反馈和重要新闻', cron: '0 9 * * 1', prompt: '请分析以下竞品本周的动态：产品更新、用户反馈、市场动作。生成一份简洁的竞品周报。' },
  { id: 4, name: '股价监控与预警', icon: '📈', desc: '每天追踪关注的股票价格变动，异常波动时自动预警', cron: '0 16 * * 1-5', prompt: '请检查今日股市行情，重点关注异常波动的股票，生成简要分析报告。' },
  { id: 5, name: '安全漏洞扫描', icon: 'EQ', desc: '定期扫描代码仓库，发现经过验证的中高危安全漏洞', cron: '0 10 * * *', prompt: '请对当前工作区的代码进行安全扫描，重点关注：SQL注入、XSS、敏感信息泄露、依赖漏洞。' },
  { id: 6, name: '扫描提交发现 Bug', icon: '', desc: '分析最近的代码提交，发现可能导致严重后果的高危 Bug', cron: '0 12 * * *', prompt: '请分析最近的代码提交记录，识别可能导致严重后果的高危 Bug，给出修复建议。' },
  { id: 7, name: '补充测试覆盖', icon: '⟳', desc: '识别最近变更中缺少测试的高风险代码，自动补充测试', cron: '0 15 * * *', prompt: '请识别最近代码变更中缺少测试覆盖的高风险部分，建议需要补充的测试用例。' },
  { id: 8, name: '每日变更摘要', icon: '🗄', desc: '每天汇总代码仓库的变更情况，生成团队可读的工程日报', cron: '0 18 * * *', prompt: '请总结今天代码仓库的所有变更，按模块分类，生成一份简洁的工程日报。' },
]

function openCreateDialog() {
  editingTask.value = null
  form.value = { name: '', description: '', cron: '', prompt: '', enabled: true }
  showDialog.value = true
}

function openEditDialog(task: ScheduledTask) {
  editingTask.value = task
  form.value = {
    name: task.name,
    description: task.description,
    cron: task.cron,
    prompt: task.prompt,
    enabled: task.enabled,
  }
  showDialog.value = true
}

function closeDialog() {
  showDialog.value = false
  editingTask.value = null
}

function saveTask() {
  const data = {
    name: form.value.name.trim(),
    description: form.value.description.trim(),
    cron: form.value.cron.trim(),
    prompt: form.value.prompt.trim(),
    actionType: 'chat' as const,
    enabled: form.value.enabled,
  }

  if (editingTask.value) {
    store.updateTask(editingTask.value.id, data)
  } else {
    store.addTask(data)
  }
  closeDialog()
}

function createFromTemplate(t: typeof templates[0]) {
  store.addTask({
    name: t.name,
    description: t.desc,
    cron: t.cron,
    prompt: t.prompt,
    actionType: 'chat',
    enabled: false,
  })
  activeTab.value = 'tasks'
}

function confirmDelete(id: string) {
  if (confirm('确定要删除这个任务吗？')) {
    store.deleteTask(id)
  }
}

async function runNow(id: string) {
  await executeTask(id)
}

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
.automation-page {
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

.page-title { font-size: 24px; font-weight: 600; color: #fff; margin: 0 0 6px 0; }
.page-desc { font-size: 13px; color: #808080; margin: 0; }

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

/* Stats */
.stats-row {
  display: grid;
  grid-template-columns: repeat(4, 1fr);
  gap: 12px;
  margin-bottom: 28px;
}

.stat-card {
  padding: 16px;
  border: 1px solid var(--divider-secondary);
  border-radius: 8px;
}

.stat-value { font-size: 24px; font-weight: 600; color: #fff; }
.stat-label { font-size: 12px; color: #808080; margin-top: 4px; }
.stat-card.active .stat-value { color: #3fb950; }
.stat-card.stopped .stat-value { color: #808080; }
.stat-card.failed .stat-value { color: #f85149; }

/* Tabs */
.page-tabs {
  display: flex;
  align-items: center;
  gap: 24px;
  margin-bottom: 28px;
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
  display: flex;
  align-items: center;
  gap: 6px;
}
.tab-btn:hover { color: #e0e0e0; }
.tab-btn.active { color: #fff; }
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

/* Task List */
.task-list { display: flex; flex-direction: column; gap: 8px; }

.task-card {
  padding: 16px;
  border: 1px solid var(--divider-secondary);
  border-radius: 8px;
  transition: all 0.15s;
}
.task-card:hover { border-color: var(--border-default); }

.task-card-header {
  display: flex;
  align-items: center;
  justify-content: space-between;
  margin-bottom: 6px;
}

.task-name { font-size: 14px; font-weight: 500; color: #fff; }
.task-desc { font-size: 12px; color: #808080; margin-bottom: 10px; }

.task-meta {
  display: flex;
  align-items: center;
  gap: 16px;
  margin-bottom: 12px;
  flex-wrap: wrap;
}

.cron-code {
  font-family: var(--font-mono, monospace);
  font-size: 12px;
  color: #818CF8;
  background: rgba(99, 102, 241, 0.1);
  padding: 2px 8px;
  border-radius: 4px;
}

.task-time { font-size: 11px; color: #606060; }

.task-actions { display: flex; gap: 8px; }

.action-btn {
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
.action-btn:hover { background: var(--bg-hover); color: #fff; }
.action-btn.danger:hover { background: rgba(248, 81, 73, 0.15); color: #f85149; border-color: rgba(248, 81, 73, 0.3); }

/* Toggle */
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

/* History */
.history-list { display: flex; flex-direction: column; gap: 4px; }

.history-item {
  padding: 12px 16px;
  display: flex;
  align-items: flex-start;
  gap: 12px;
  border-radius: 8px;
  transition: background 0.15s;
}
.history-item:hover { background: var(--bg-hover); }

.history-status {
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
.history-status.success { background: rgba(63, 185, 80, 0.15); color: #3fb950; }
.history-status.failed { background: rgba(248, 81, 73, 0.15); color: #f85149; }
.history-status.running { background: rgba(88, 166, 255, 0.15); color: #58a6ff; }

.history-status .spinner {
  width: 12px;
  height: 12px;
  border: 2px solid #333;
  border-top-color: #58a6ff;
  border-radius: 50%;
  animation: spin 0.8s linear infinite;
}

@keyframes spin { to { transform: rotate(360deg); } }

.history-info { flex: 1; min-width: 0; }
.history-task { font-size: 13px; font-weight: 500; color: #fff; margin-bottom: 2px; }
.history-result { font-size: 12px; color: #808080; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }

.history-time { text-align: right; flex-shrink: 0; }
.history-time div:first-child { font-size: 11px; color: #606060; }
.history-duration { font-size: 10px; color: #505050; margin-top: 2px; }

/* Templates */
.templates-grid {
  display: grid;
  grid-template-columns: repeat(3, 1fr);
  gap: 16px;
}

.template-card {
  padding: 20px;
  border: 1px solid var(--divider-secondary);
  border-radius: 8px;
  transition: all 0.15s;
  cursor: pointer;
}
.template-card:hover { border-color: var(--border-default); background: var(--bg-hover); }

.template-icon {
  width: 56px;
  height: 56px;
  border-radius: 8px;
  background: #fff;
  margin-bottom: 12px;
  position: relative;
  padding-top: 10px;
}

.window-dots { position: absolute; top: 8px; left: 10px; display: flex; gap: 4px; }
.window-dots .dot { width: 8px; height: 8px; border-radius: 50%; }
.window-dots .dot.red { background: #ff5f57; }
.window-dots .dot.yellow { background: #ffbd2e; }
.window-dots .dot.green { background: #28ca42; }

.template-symbol { text-align: center; font-size: 28px; font-weight: 500; color: #000; margin-top: 8px; }
.template-name { font-size: 14px; font-weight: 500; color: #fff; margin-bottom: 6px; }
.template-desc { font-size: 12px; color: #808080; line-height: 1.5; }

.empty-state {
  padding: 60px 20px;
  text-align: center;
  color: #606060;
  font-size: 13px;
}

/* Cron presets */
.cron-presets {
  display: flex;
  gap: 6px;
  flex-wrap: wrap;
  margin-top: 8px;
}

.preset-btn {
  padding: 3px 10px;
  border: 1px solid var(--border-default);
  border-radius: 4px;
  background: transparent;
  color: #a0a0a0;
  font-size: 11px;
  cursor: pointer;
  font-family: var(--font-sans);
  transition: all 0.15s;
}
.preset-btn:hover { background: var(--bg-hover); color: #fff; }

.cron-preview {
  margin-top: 6px;
  font-size: 11px;
  color: #818CF8;
}

.cron-input { font-family: var(--font-mono, monospace); }

/* Modal */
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
.modal-header h3 { margin: 0; font-size: 16px; color: #fff; }
.modal-close { background: none; border: none; color: #808080; font-size: 20px; cursor: pointer; padding: 0 4px; }
.modal-close:hover { color: #fff; }

.modal-body { padding: 20px; overflow-y: auto; flex: 1; }
.form-row { margin-bottom: 16px; }
.form-row label { display: block; font-size: 13px; color: #c0c0c0; margin-bottom: 6px; font-weight: 500; }
.form-hint { font-weight: 400; color: #606060; font-size: 12px; }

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

.checkbox-label {
  display: flex !important;
  align-items: center;
  gap: 8px;
  cursor: pointer;
}
.checkbox-label input[type="checkbox"] {
  width: 16px;
  height: 16px;
  accent-color: #3fb950;
}

.modal-footer {
  display: flex;
  justify-content: flex-end;
  gap: 8px;
  padding: 16px 20px;
  border-top: 1px solid var(--divider-secondary);
}
</style>

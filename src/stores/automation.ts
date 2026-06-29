/**
 * 定时任务 Store — 管理定时任务的创建、编辑、执行历史
 * 数据持久化到 localStorage
 */
import { ref, computed } from 'vue'
import { defineStore } from 'pinia'

export interface TaskRun {
  id: string
  executed_at: string
  status: 'success' | 'failed' | 'running'
  duration?: number
  result?: string
  error?: string
}

export interface ScheduledTask {
  id: string
  name: string
  description: string
  cron: string
  prompt: string
  actionType: 'chat'
  enabled: boolean
  lastRun?: string
  nextRun?: string
  history: TaskRun[]
  created_at: string
}

const STORAGE_KEY = 'ckun-automation-tasks'

function loadTasks(): ScheduledTask[] {
  try {
    const raw = localStorage.getItem(STORAGE_KEY)
    return raw ? JSON.parse(raw) : getDefaultTasks()
  } catch {
    return getDefaultTasks()
  }
}

function saveTasks(tasks: ScheduledTask[]): void {
  localStorage.setItem(STORAGE_KEY, JSON.stringify(tasks))
}

function getDefaultTasks(): ScheduledTask[] {
  const now = new Date().toISOString()
  return [
    {
      id: 'task-daily-news',
      name: '每日 AI 新闻简报',
      description: '每天早上推送 AI 行业热点新闻摘要与趋势分析',
      cron: '0 9 * * *',
      prompt: '请搜索并总结今天 AI 行业的 5 条重要新闻，包括：标题、摘要、影响分析。按重要性排序。',
      actionType: 'chat',
      enabled: false,
      history: [],
      created_at: now,
    },
    {
      id: 'task-competitor',
      name: '每周竞品动态追踪',
      description: '定期追踪竞品的产品更新、社区反馈和重要新闻',
      cron: '0 9 * * 1',
      prompt: '请分析以下竞品本周的动态：产品更新、用户反馈、市场动作。生成一份简洁的竞品周报。',
      actionType: 'chat',
      enabled: false,
      history: [],
      created_at: now,
    },
    {
      id: 'task-code-review',
      name: '安全漏洞扫描',
      description: '定期扫描代码仓库，发现经过验证的中高危安全漏洞',
      cron: '0 10 * * *',
      prompt: '请对当前工作区的代码进行安全扫描，重点关注：SQL注入、XSS、敏感信息泄露、依赖漏洞。列出发现的风险及修复建议。',
      actionType: 'chat',
      enabled: false,
      history: [],
      created_at: now,
    },
    {
      id: 'task-daily-summary',
      name: '每日变更摘要',
      description: '每天汇总代码仓库的变更情况，生成团队可读的工程日报',
      cron: '0 18 * * *',
      prompt: '请总结今天代码仓库的所有变更，按模块分类，生成一份简洁的工程日报，包括：新增功能、修复 Bug、重构、待办事项。',
      actionType: 'chat',
      enabled: false,
      history: [],
      created_at: now,
    },
  ]
}

export const useAutomationStore = defineStore('automation', () => {
  const tasks = ref<ScheduledTask[]>(loadTasks())

  const enabledTasks = computed(() => tasks.value.filter(t => t.enabled))
  const stoppedTasks = computed(() => tasks.value.filter(t => !t.enabled))

  const stats = computed(() => ({
    total: tasks.value.length,
    enabled: enabledTasks.value.length,
    stopped: stoppedTasks.value.length,
    recentFailed: tasks.value.reduce((acc, t) => {
      const last = t.history[0]
      if (last && last.status === 'failed') {
        const hours = (Date.now() - new Date(last.executed_at).getTime()) / 3600000
        if (hours < 24) acc++
      }
      return acc
    }, 0),
  }))

  function addTask(data: Omit<ScheduledTask, 'id' | 'history' | 'created_at'>): string {
    const now = new Date().toISOString()
    const id = `task-${Date.now()}-${Math.random().toString(36).slice(2, 6)}`
    const task: ScheduledTask = {
      ...data,
      id,
      history: [],
      created_at: now,
      nextRun: computeNextRun(data.cron),
    }
    tasks.value.push(task)
    saveTasks(tasks.value)
    return id
  }

  function updateTask(id: string, updates: Partial<Omit<ScheduledTask, 'id' | 'history' | 'created_at'>>): void {
    const idx = tasks.value.findIndex(t => t.id === id)
    if (idx !== -1) {
      const updated = { ...tasks.value[idx], ...updates }
      if (updates.cron && updates.cron !== tasks.value[idx].cron) {
        updated.nextRun = computeNextRun(updates.cron)
      }
      tasks.value[idx] = updated
      saveTasks(tasks.value)
    }
  }

  function deleteTask(id: string): void {
    tasks.value = tasks.value.filter(t => t.id !== id)
    saveTasks(tasks.value)
  }

  function toggleTask(id: string): void {
    const task = tasks.value.find(t => t.id === id)
    if (task) {
      task.enabled = !task.enabled
      if (task.enabled) {
        task.nextRun = computeNextRun(task.cron)
      }
      saveTasks(tasks.value)
    }
  }

  function addRunLog(taskId: string, log: Omit<TaskRun, 'id' | 'executed_at'>): void {
    const task = tasks.value.find(t => t.id === taskId)
    if (task) {
      const entry: TaskRun = {
        ...log,
        id: `run-${Date.now()}`,
        executed_at: new Date().toISOString(),
      }
      task.history.unshift(entry)
      if (task.history.length > 50) task.history = task.history.slice(0, 50)
      task.lastRun = entry.executed_at
      saveTasks(tasks.value)
    }
  }

  /** 获取所有执行历史（跨任务） */
  const allHistory = computed(() => {
    const runs: (TaskRun & { taskName: string; taskId: string })[] = []
    for (const task of tasks.value) {
      for (const run of task.history) {
        runs.push({ ...run, taskName: task.name, taskId: task.id })
      }
    }
    runs.sort((a, b) => new Date(b.executed_at).getTime() - new Date(a.executed_at).getTime())
    return runs
  })

  return {
    tasks,
    enabledTasks,
    stoppedTasks,
    stats,
    allHistory,
    addTask,
    updateTask,
    deleteTask,
    toggleTask,
    addRunLog,
  }
})

/**
 * 简单 cron 解析器 — 计算下次执行时间
 * 支持标准 5 字段: 分 时 日 月 星期
 */
export function computeNextRun(cron: string): string | null {
  try {
    const parts = cron.trim().split(/\s+/)
    if (parts.length !== 5) return null

    const [minField, hourField, domField, monthField, dowField] = parts
    const now = new Date()
    // 从下一分钟开始查找
    const check = new Date(now.getTime() + 60000)
    check.setSeconds(0, 0)

    // 最多查找 366 天
    for (let i = 0; i < 366 * 24 * 60; i++) {
      if (
        matchField(check.getMinutes(), minField) &&
        matchField(check.getHours(), hourField) &&
        matchField(check.getDate(), domField) &&
        matchField(check.getMonth() + 1, monthField) &&
        matchField(check.getDay(), dowField)
      ) {
        return check.toISOString()
      }
      check.setMinutes(check.getMinutes() + 1)
    }
    return null
  } catch {
    return null
  }
}

function matchField(value: number, field: string): boolean {
  if (field === '*') return true

  // 处理逗号分隔的多个值
  const parts = field.split(',')
  for (const part of parts) {
    const trimmed = part.trim()

    // 范围: 1-5
    if (trimmed.includes('-')) {
      const [start, end] = trimmed.split('-').map(Number)
      if (value >= start && value <= end) return true
      continue
    }

    // 步长: */5 或 1-10/2
    if (trimmed.includes('/')) {
      const [range, step] = trimmed.split('/')
      const stepNum = Number(step)
      if (range === '*') {
        if (value % stepNum === 0) return true
      } else if (range.includes('-')) {
        const [start, end] = range.split('-').map(Number)
        if (value >= start && value <= end && (value - start) % stepNum === 0) return true
      }
      continue
    }

    // 单个值
    if (Number(trimmed) === value) return true
  }

  return false
}

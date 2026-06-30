/**
 * 定时任务调度器 Composable
 * 使用 setInterval 每 30 秒检查一次，到时间后触发执行
 * 使用引用计数避免多个组件实例互相干扰
 */
import { onMounted, onUnmounted } from 'vue'
import { useAutomationStore, computeNextRun } from '@/stores/automation'
import { useChatStore } from '@/stores/chat'

let timer: ReturnType<typeof setInterval> | null = null
let refCount = 0

export function useScheduler() {
  const automationStore = useAutomationStore()
  const chatStore = useChatStore()
  const runningTasks = new Set<string>()

  function checkAndRun() {
    const now = new Date()
    const tasks = automationStore.enabledTasks

    for (const task of tasks) {
      if (!task.nextRun) continue
      if (runningTasks.has(task.id)) continue

      const nextRun = new Date(task.nextRun)
      if (now >= nextRun) {
        executeTask(task.id)
      }
    }
  }

  async function executeTask(taskId: string) {
    if (runningTasks.has(taskId)) return
    runningTasks.add(taskId)

    const task = automationStore.tasks.find(t => t.id === taskId)
    if (!task) {
      runningTasks.delete(taskId)
      return
    }

    const startTime = Date.now()

    // 记录开始
    automationStore.addRunLog(taskId, {
      status: 'running',
    })

    try {
      // 创建新会话并发送 prompt
      const title = `[定时] ${task.name}`
      await chatStore.sendMessageToNewConversation(task.prompt, title)

      // 记录成功
      const duration = Date.now() - startTime
      const lastMsg = chatStore.messages[chatStore.messages.length - 1]
      automationStore.addRunLog(taskId, {
        status: 'success',
        duration,
        result: lastMsg?.content?.slice(0, 200) || '已执行',
      })
    } catch (err: any) {
      const duration = Date.now() - startTime
      automationStore.addRunLog(taskId, {
        status: 'failed',
        duration,
        error: err.message || String(err),
      })
    } finally {
      // 更新下次执行时间
      const nextRun = computeNextRun(task.cron)
      automationStore.updateTask(taskId, { nextRun: nextRun || undefined })
      runningTasks.delete(taskId)
    }
  }

  function start() {
    refCount++
    if (timer) return
    // 立即检查一次
    checkAndRun()
    // 每 30 秒检查
    timer = setInterval(checkAndRun, 30000)
  }

  function stop() {
    refCount = Math.max(0, refCount - 1)
    if (refCount === 0 && timer) {
      clearInterval(timer)
      timer = null
    }
  }

  onMounted(() => {
    start()
  })

  onUnmounted(() => {
    stop()
  })

  return { start, stop, executeTask }
}

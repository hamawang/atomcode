//! 定时任务调度器
//!
//! 提供 cron 表达式解析、任务调度循环和时区支持。
//! 任务持久化到 `~/.atomcode/scheduler/tasks.json`。

pub mod executor;
pub mod task;

use serde::{Deserialize, Serialize};
use std::path::PathBuf;
use std::sync::Arc;
use tokio::sync::{RwLock, Semaphore};

use self::task::{ScheduledTask, TaskListResponse, TaskStatus};

/// 最大并发执行任务数
const MAX_CONCURRENT_TASKS: usize = 4;

/// 调度器配置
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SchedulerConfig {
    /// API 认证密钥（为空则不启用认证）
    #[serde(default)]
    pub api_key: String,
    /// 最大并发执行数
    #[serde(default = "default_max_concurrent")]
    pub max_concurrent: usize,
}

fn default_max_concurrent() -> usize {
    MAX_CONCURRENT_TASKS
}

impl Default for SchedulerConfig {
    fn default() -> Self {
        Self {
            api_key: String::new(),
            max_concurrent: MAX_CONCURRENT_TASKS,
        }
    }
}

/// 调度器状态
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct SchedulerState {
    /// 所有已注册的任务
    pub tasks: Vec<ScheduledTask>,
    /// 调度器配置
    #[serde(default)]
    pub config: SchedulerConfig,
}

impl SchedulerState {
    /// 持久化文件路径
    fn storage_path() -> PathBuf {
        let home = dirs::home_dir().unwrap_or_else(|| PathBuf::from("."));
        home.join(".atomcode").join("scheduler").join("tasks.json")
    }

    /// 从磁盘加载状态（异步）
    pub async fn load() -> Self {
        let path = Self::storage_path();
        if path.exists() {
            match tokio::fs::read_to_string(&path).await {
                Ok(json) => serde_json::from_str(&json).unwrap_or_default(),
                Err(_) => Self::default(),
            }
        } else {
            Self::default()
        }
    }

    /// 持久化到磁盘（异步）
    pub async fn save(&self) -> Result<(), String> {
        let path = Self::storage_path();
        if let Some(parent) = path.parent() {
            tokio::fs::create_dir_all(parent)
                .await
                .map_err(|e| format!("创建目录失败: {}", e))?;
        }
        let json = serde_json::to_string_pretty(self)
            .map_err(|e| format!("序列化失败: {}", e))?;
        tokio::fs::write(&path, json)
            .await
            .map_err(|e| format!("写入文件失败: {}", e))
    }
}

/// 调度器核心
pub struct Scheduler {
    state: Arc<RwLock<SchedulerState>>,
    /// 并发执行信号量
    semaphore: Arc<Semaphore>,
}

impl Scheduler {
    /// 创建新的调度器实例（异步）
    pub async fn new() -> Self {
        let state = SchedulerState::load().await;
        let max_concurrent = state.config.max_concurrent;
        Self {
            state: Arc::new(RwLock::new(state)),
            semaphore: Arc::new(Semaphore::new(max_concurrent)),
        }
    }

    /// 验证 API key。未配置 key 时始终返回 true。
    pub async fn verify_api_key(&self, provided_key: Option<&str>) -> bool {
        let state = self.state.read().await;
        if state.config.api_key.is_empty() {
            return true;
        }
        match provided_key {
            Some(key) => key == state.config.api_key,
            None => false,
        }
    }

    /// 获取所有任务列表
    pub async fn list_tasks(&self) -> TaskListResponse {
        let state = self.state.read().await;
        let tasks = state.tasks.clone();
        let total = tasks.len();
        TaskListResponse { tasks, total }
    }

    /// 创建新任务
    pub async fn create_task(
        &self,
        req: task::CreateTaskRequest,
        default_working_dir: String,
    ) -> Result<ScheduledTask, String> {
        // 验证 cron 表达式
        ScheduledTask::validate_cron(&req.cron_expr)?;

        let mut task = ScheduledTask::from_request(req, default_working_dir)?;
        // 计算下一次执行时间
        task.next_run_at = task.compute_next_run();

        let result = task.clone();

        let mut state = self.state.write().await;
        state.tasks.push(task);
        state.save().await?;

        Ok(result)
    }

    /// 删除任务
    pub async fn delete_task(&self, task_id: &str) -> Result<(), String> {
        let mut state = self.state.write().await;
        let len_before = state.tasks.len();
        state.tasks.retain(|t| t.id != task_id);
        if state.tasks.len() == len_before {
            return Err(format!("任务 {} 不存在", task_id));
        }
        state.save().await
    }

    /// 获取单个任务
    pub async fn get_task(&self, task_id: &str) -> Option<ScheduledTask> {
        let state = self.state.read().await;
        state.tasks.iter().find(|t| t.id == task_id).cloned()
    }

    /// 更新任务
    pub async fn update_task(
        &self,
        task_id: &str,
        req: task::UpdateTaskRequest,
    ) -> Result<ScheduledTask, String> {
        let mut state = self.state.write().await;
        let task = state
            .tasks
            .iter_mut()
            .find(|t| t.id == task_id)
            .ok_or_else(|| format!("任务 {} 不存在", task_id))?;

        if let Some(name) = req.name {
            task.name = name;
        }
        if let Some(cron_expr) = req.cron_expr {
            ScheduledTask::validate_cron(&cron_expr)?;
            task.cron_expr = cron_expr;
        }
        if let Some(tz) = req.timezone {
            task.timezone = tz;
        }
        if let Some(prompt) = req.prompt {
            task.prompt = prompt;
        }
        if let Some(wd) = req.working_dir {
            task.working_dir = wd;
        }
        if let Some(status) = req.status {
            task.status = status;
        }

        task.updated_at = chrono::Utc::now().to_rfc3339();
        task.next_run_at = task.compute_next_run();

        let result = task.clone();
        state.save().await?;
        Ok(result)
    }

    /// 立即执行任务
    pub async fn run_task_now(&self, task_id: &str) -> Result<task::TaskExecutionRecord, String> {
        // 获取并发许可
        let permit = self.semaphore.clone().acquire_owned().await
            .map_err(|e| format!("获取并发许可失败: {}", e))?;

        let config_path = crate::config::Config::default_path();
        let config = crate::config::Config::load(&config_path)
            .map_err(|e| format!("加载配置失败: {}", e))?;

        let mut state = self.state.write().await;
        let task = state
            .tasks
            .iter_mut()
            .find(|t| t.id == task_id)
            .ok_or_else(|| format!("任务 {} 不存在", task_id))?;

        // 标记为运行中
        task.status = TaskStatus::Running;
        let task_clone = task.clone();
        drop(state); // 释放锁，允许其他操作

        // 执行任务
        let result = executor::execute_task(&task_clone, &config).await;
        let record = executor::create_execution_record(&result);

        // 更新任务状态
        let mut state = self.state.write().await;
        if let Some(task) = state.tasks.iter_mut().find(|t| t.id == task_id) {
            task.status = TaskStatus::Enabled;
            task.last_run_at = Some(chrono::Utc::now().to_rfc3339());
            task.next_run_at = task.compute_next_run();
            task.add_execution_record(record.clone());
            let _ = state.save().await;
        }

        drop(permit);
        Ok(record)
    }

    /// 获取待执行的任务列表（供调度循环使用）
    pub async fn pending_tasks(&self) -> Vec<ScheduledTask> {
        let state = self.state.read().await;
        let now = chrono::Utc::now();

        state
            .tasks
            .iter()
            .filter(|t| t.status == TaskStatus::Enabled)
            .filter(|t| {
                // 检查是否到了执行时间
                if let Some(ref next_run) = t.next_run_at {
                    if let Ok(next_time) = chrono::DateTime::parse_from_rfc3339(next_run) {
                        return now >= next_time;
                    }
                }
                false
            })
            .cloned()
            .collect()
    }

    /// 启动调度循环
    ///
    /// 每 30 秒检查一次是否有待执行的任务，执行后更新下次执行时间。
    pub fn start_loop(scheduler: Arc<Scheduler>) {
        tokio::spawn(async move {
            let mut interval = tokio::time::interval(tokio::time::Duration::from_secs(30));
            loop {
                interval.tick().await;
                let pending = scheduler.pending_tasks().await;
                for task in pending {
                    let scheduler = scheduler.clone();
                    tokio::spawn(async move {
                        let _ = scheduler.run_task_now(&task.id).await;
                    });
                }
            }
        });
    }
}

impl Default for Scheduler {
    fn default() -> Self {
        let state = SchedulerState::default();
        Self {
            state: Arc::new(RwLock::new(state)),
            semaphore: Arc::new(Semaphore::new(MAX_CONCURRENT_TASKS)),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use task::CreateTaskRequest;

    #[tokio::test]
    async fn test_scheduler_create_and_list() {
        let scheduler = Scheduler::new().await;
        let req = CreateTaskRequest {
            name: "test-scheduler".to_string(),
            cron_expr: "0 0 * * * * *".to_string(),
            timezone: "UTC".to_string(),
            prompt: "echo hello".to_string(),
            working_dir: Some("/tmp".to_string()),
        };

        let task = scheduler
            .create_task(req, "/tmp".to_string())
            .await
            .unwrap();
        assert_eq!(task.name, "test-scheduler");
        assert!(task.next_run_at.is_some());

        let list = scheduler.list_tasks().await;
        assert!(list.total >= 1);

        // 清理：删除测试任务
        let _ = scheduler.delete_task(&task.id).await;
    }

    #[tokio::test]
    async fn test_scheduler_invalid_cron() {
        let scheduler = Scheduler::new().await;
        let req = CreateTaskRequest {
            name: "bad-cron".to_string(),
            cron_expr: "invalid cron".to_string(),
            timezone: "UTC".to_string(),
            prompt: "test".to_string(),
            working_dir: None,
        };

        let result = scheduler.create_task(req, "/tmp".to_string()).await;
        assert!(result.is_err());
    }

    #[tokio::test]
    async fn test_scheduler_delete_nonexistent() {
        let scheduler = Scheduler::new().await;
        let result = scheduler.delete_task("nonexistent-id").await;
        assert!(result.is_err());
    }

    #[tokio::test]
    async fn test_scheduler_update_task() {
        let scheduler = Scheduler::new().await;
        let req = CreateTaskRequest {
            name: "update-test".to_string(),
            cron_expr: "0 0 * * * * *".to_string(),
            timezone: "UTC".to_string(),
            prompt: "test".to_string(),
            working_dir: Some("/tmp".to_string()),
        };

        let task = scheduler.create_task(req, "/tmp".to_string()).await.unwrap();

        let update = task::UpdateTaskRequest {
            name: Some("updated-name".to_string()),
            cron_expr: None,
            timezone: None,
            prompt: None,
            working_dir: None,
            status: Some(TaskStatus::Disabled),
        };

        let updated = scheduler.update_task(&task.id, update).await.unwrap();
        assert_eq!(updated.name, "updated-name");
        assert_eq!(updated.status, TaskStatus::Disabled);

        // 清理
        let _ = scheduler.delete_task(&task.id).await;
    }
}

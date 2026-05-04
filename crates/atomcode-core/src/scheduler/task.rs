//! 定时任务定义与状态管理。

use serde::{Deserialize, Serialize};
use uuid::Uuid;

/// 任务状态
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum TaskStatus {
    /// 已启用，等待调度
    Enabled,
    /// 已禁用，不会被调度
    Disabled,
    /// 正在执行中
    Running,
}

/// 任务执行结果记录
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TaskExecutionRecord {
    /// 执行 ID
    pub id: String,
    /// 开始时间（RFC3339）
    pub started_at: String,
    /// 结束时间（RFC3339），执行中为 None
    pub finished_at: Option<String>,
    /// 是否成功
    pub success: bool,
    /// 输出摘要（最多 1000 字符）
    pub output: Option<String>,
    /// 错误信息
    pub error: Option<String>,
}

/// 定时任务定义
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ScheduledTask {
    /// 任务 ID
    pub id: String,
    /// 任务名称
    pub name: String,
    /// Cron 表达式（标准 5 字段格式：分 时 日 月 周）
    pub cron_expr: String,
    /// 时区（IANA 格式，如 "Asia/Shanghai"，默认 UTC）
    #[serde(default = "default_timezone")]
    pub timezone: String,
    /// 要执行的 prompt
    pub prompt: String,
    /// 工作目录
    pub working_dir: String,
    /// 任务状态
    pub status: TaskStatus,
    /// 最近一次执行时间（RFC3339）
    pub last_run_at: Option<String>,
    /// 下一次执行时间（RFC3339）
    pub next_run_at: Option<String>,
    /// 执行历史（最近 50 条）
    #[serde(default)]
    pub history: Vec<TaskExecutionRecord>,
    /// 创建时间（RFC3339）
    pub created_at: String,
    /// 更新时间（RFC3339）
    pub updated_at: String,
}

fn default_timezone() -> String {
    "UTC".to_string()
}

/// 创建任务请求
#[derive(Debug, Deserialize)]
pub struct CreateTaskRequest {
    /// 任务名称
    pub name: String,
    /// Cron 表达式
    pub cron_expr: String,
    /// 时区（可选，默认 UTC）
    #[serde(default = "default_timezone")]
    pub timezone: String,
    /// 要执行的 prompt
    pub prompt: String,
    /// 工作目录（可选，默认当前目录）
    #[serde(default)]
    pub working_dir: Option<String>,
}

/// 更新任务请求
#[derive(Debug, Deserialize)]
pub struct UpdateTaskRequest {
    pub name: Option<String>,
    pub cron_expr: Option<String>,
    pub timezone: Option<String>,
    pub prompt: Option<String>,
    pub working_dir: Option<String>,
    pub status: Option<TaskStatus>,
}

/// 任务列表响应
#[derive(Debug, Serialize)]
pub struct TaskListResponse {
    pub tasks: Vec<ScheduledTask>,
    pub total: usize,
}

impl ScheduledTask {
    /// 从创建请求构造新任务
    pub fn from_request(req: CreateTaskRequest, working_dir: String) -> Self {
        let now = chrono::Utc::now().to_rfc3339();
        Self {
            id: Uuid::new_v4().to_string(),
            name: req.name,
            cron_expr: req.cron_expr,
            timezone: req.timezone,
            prompt: req.prompt,
            working_dir: req.working_dir.unwrap_or(working_dir),
            status: TaskStatus::Enabled,
            last_run_at: None,
            next_run_at: None,
            history: Vec::new(),
            created_at: now.clone(),
            updated_at: now,
        }
    }

    /// 验证 cron 表达式是否合法
    pub fn validate_cron(expr: &str) -> Result<(), String> {
        expr.parse::<cron::Schedule>()
            .map(|_| ())
            .map_err(|e| format!("无效的 cron 表达式: {}", e))
    }

    /// 计算下一次执行时间
    pub fn compute_next_run(&self) -> Option<String> {
        let schedule = self.cron_expr.parse::<cron::Schedule>().ok()?;
        let tz = chrono_tz_from_str(&self.timezone)?;
        let now = chrono::Utc::now().with_timezone(&tz);
        schedule.after(&now).next().map(|dt| dt.to_rfc3339())
    }

    /// 添加执行记录
    pub fn add_execution_record(&mut self, record: TaskExecutionRecord) {
        self.history.push(record);
        // 保留最近 50 条
        if self.history.len() > 50 {
            self.history.drain(0..self.history.len() - 50);
        }
    }
}

/// 解析时区字符串为 chrono::FixedOffset（简化实现）
fn chrono_tz_from_str(tz: &str) -> Option<chrono::FixedOffset> {
    // 支持常见时区偏移格式 "+08:00" 或 "UTC"
    if tz == "UTC" {
        Some(chrono::FixedOffset::east_opt(0)?)
    } else if let Some(rest) = tz.strip_prefix('+') {
        parse_offset(rest, 1)
    } else if let Some(rest) = tz.strip_prefix('-') {
        parse_offset(rest, -1)
    } else {
        // 尝试解析常见 IANA 时区的固定偏移
        match tz {
            "Asia/Shanghai" | "Asia/Chongqing" | "Asia/Beijing" => {
                Some(chrono::FixedOffset::east_opt(8 * 3600)?)
            }
            "Asia/Tokyo" => Some(chrono::FixedOffset::east_opt(9 * 3600)?),
            "America/New_York" => Some(chrono::FixedOffset::east_opt(-5 * 3600)?),
            "America/Los_Angeles" => Some(chrono::FixedOffset::east_opt(-8 * 3600)?),
            "Europe/London" => Some(chrono::FixedOffset::east_opt(0)?),
            "Europe/Berlin" => Some(chrono::FixedOffset::east_opt(1 * 3600)?),
            _ => Some(chrono::FixedOffset::east_opt(0)?), // 默认 UTC
        }
    }
}

fn parse_offset(s: &str, sign: i32) -> Option<chrono::FixedOffset> {
    let parts: Vec<&str> = s.split(':').collect();
    if parts.len() != 2 {
        return None;
    }
    let hours: i32 = parts[0].parse().ok()?;
    let minutes: i32 = parts[1].parse().ok()?;
    let total_seconds = sign * (hours * 3600 + minutes * 60);
    chrono::FixedOffset::east_opt(total_seconds)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_create_task_from_request() {
        let req = CreateTaskRequest {
            name: "test-task".to_string(),
            cron_expr: "0 */2 * * *".to_string(),
            timezone: "UTC".to_string(),
            prompt: "run tests".to_string(),
            working_dir: None,
        };
        let task = ScheduledTask::from_request(req, "/tmp".to_string());
        assert_eq!(task.name, "test-task");
        assert_eq!(task.status, TaskStatus::Enabled);
        assert!(task.history.is_empty());
    }

    #[test]
    fn test_validate_cron_valid() {
        // cron crate 使用 7 字段格式：秒 分 时 日 月 周 年
        assert!(ScheduledTask::validate_cron("0 0 * * * * *").is_ok());
        assert!(ScheduledTask::validate_cron("0 0 0 * * * *").is_ok());
        assert!(ScheduledTask::validate_cron("0 */5 * * * * *").is_ok());
        assert!(ScheduledTask::validate_cron("0 0 9 * * 1-5 *").is_ok());
    }

    #[test]
    fn test_validate_cron_invalid() {
        assert!(ScheduledTask::validate_cron("invalid").is_err());
        assert!(ScheduledTask::validate_cron("* * *").is_err());
        assert!(ScheduledTask::validate_cron("").is_err());
    }

    #[test]
    fn test_compute_next_run() {
        let task = ScheduledTask {
            id: "test".to_string(),
            name: "test".to_string(),
            cron_expr: "0 0 0 1 1 * *".to_string(), // 每年 1 月 1 日 00:00
            timezone: "UTC".to_string(),
            prompt: "".to_string(),
            working_dir: "/tmp".to_string(),
            status: TaskStatus::Enabled,
            last_run_at: None,
            next_run_at: None,
            history: vec![],
            created_at: "".to_string(),
            updated_at: "".to_string(),
        };
        let next = task.compute_next_run();
        assert!(next.is_some());
    }

    #[test]
    fn test_timezone_parsing() {
        assert!(chrono_tz_from_str("UTC").is_some());
        assert!(chrono_tz_from_str("+08:00").is_some());
        assert!(chrono_tz_from_str("-05:00").is_some());
        assert!(chrono_tz_from_str("Asia/Shanghai").is_some());
        assert!(chrono_tz_from_str("Unknown/Zone").is_some()); // defaults to UTC
    }

    #[test]
    fn test_add_execution_record() {
        let mut task = ScheduledTask {
            id: "test".to_string(),
            name: "test".to_string(),
            cron_expr: "* * * * *".to_string(),
            timezone: "UTC".to_string(),
            prompt: "".to_string(),
            working_dir: "/tmp".to_string(),
            status: TaskStatus::Enabled,
            last_run_at: None,
            next_run_at: None,
            history: vec![],
            created_at: "".to_string(),
            updated_at: "".to_string(),
        };

        for i in 0..55 {
            task.add_execution_record(TaskExecutionRecord {
                id: format!("exec-{}", i),
                started_at: chrono::Utc::now().to_rfc3339(),
                finished_at: Some(chrono::Utc::now().to_rfc3339()),
                success: true,
                output: None,
                error: None,
            });
        }

        // 只保留最近 50 条
        assert_eq!(task.history.len(), 50);
        assert_eq!(task.history[0].id, "exec-5");
    }

    #[test]
    fn test_task_status_serialization() {
        let status = TaskStatus::Enabled;
        let json = serde_json::to_string(&status).unwrap();
        assert_eq!(json, "\"enabled\"");

        let status = TaskStatus::Disabled;
        let json = serde_json::to_string(&status).unwrap();
        assert_eq!(json, "\"disabled\"");

        let status = TaskStatus::Running;
        let json = serde_json::to_string(&status).unwrap();
        assert_eq!(json, "\"running\"");
    }
}

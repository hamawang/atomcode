//! 定时任务定义与状态管理。

use serde::{Deserialize, Serialize};
use uuid::Uuid;

/// prompt 最大长度（字符数）
const MAX_PROMPT_LEN: usize = 100_000;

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

/// 验证 prompt 长度
fn validate_prompt(prompt: &str) -> Result<(), String> {
    if prompt.is_empty() {
        return Err("prompt 不能为空".to_string());
    }
    if prompt.chars().count() > MAX_PROMPT_LEN {
        return Err(format!(
            "prompt 长度超过限制（{} 字符，最大 {} 字符）",
            prompt.chars().count(),
            MAX_PROMPT_LEN
        ));
    }
    Ok(())
}

impl ScheduledTask {
    /// 从创建请求构造新任务
    pub fn from_request(req: CreateTaskRequest, working_dir: String) -> Result<Self, String> {
        validate_prompt(&req.prompt)?;
        let now = chrono::Utc::now().to_rfc3339();
        Ok(Self {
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
        })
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
        let tz = chrono_tz_from_str(&self.timezone).ok()?;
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

/// 解析 IANA 时区字符串为 chrono::FixedOffset。
///
/// 使用 `chrono-tz` 进行完整的 IANA 时区解析，
/// 同时保留对 "+08:00" 等显式偏移格式的支持。
/// 无法识别的时区返回错误而非静默降级。
fn chrono_tz_from_str(tz: &str) -> Result<chrono::FixedOffset, String> {
    if tz == "UTC" {
        return chrono::FixedOffset::east_opt(0)
            .ok_or_else(|| "无效的 UTC 偏移".to_string());
    }
    if let Some(rest) = tz.strip_prefix('+') {
        return parse_offset(rest, 1);
    }
    if let Some(rest) = tz.strip_prefix('-') {
        return parse_offset(rest, -1);
    }
    // 使用 chrono-tz 解析 IANA 时区
    match tz.parse::<chrono_tz::Tz>() {
        Ok(tz_obj) => {
            let now_utc = chrono::Utc::now();
            let now_in_tz = now_utc.with_timezone(&tz_obj);
            use chrono::Offset;
            let offset_secs = now_in_tz.offset().fix().local_minus_utc();
            chrono::FixedOffset::east_opt(offset_secs)
                .ok_or_else(|| format!("时区 '{}' 的偏移值无效", tz))
        }
        Err(_) => Err(format!(
            "无法识别的时区 '{}'。请使用有效的 IANA 时区名称（如 'Asia/Shanghai'）或偏移格式（如 '+08:00'）",
            tz
        )),
    }
}

fn parse_offset(s: &str, sign: i32) -> Result<chrono::FixedOffset, String> {
    let parts: Vec<&str> = s.split(':').collect();
    if parts.len() != 2 {
        return Err(format!("无效的时区偏移格式"));
    }
    let hours: i32 = parts[0].parse().map_err(|_| format!("无效的小时数: '{}'", parts[0]))?;
    let minutes: i32 = parts[1].parse().map_err(|_| format!("无效的分钟数: '{}'", parts[1]))?;
    let total_seconds = sign * (hours * 3600 + minutes * 60);
    chrono::FixedOffset::east_opt(total_seconds)
        .ok_or_else(|| format!("时区偏移计算失败"))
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
        let task = ScheduledTask::from_request(req, "/tmp".to_string()).unwrap();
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
    fn test_timezone_parsing_valid() {
        assert!(chrono_tz_from_str("UTC").is_ok());
        assert!(chrono_tz_from_str("+08:00").is_ok());
        assert!(chrono_tz_from_str("-05:00").is_ok());
        assert!(chrono_tz_from_str("Asia/Shanghai").is_ok());
        assert!(chrono_tz_from_str("America/New_York").is_ok());
    }

    #[test]
    fn test_timezone_parsing_invalid() {
        assert!(chrono_tz_from_str("Unknown/Zone").is_err());
        assert!(chrono_tz_from_str("NotATimezone").is_err());
        assert!(chrono_tz_from_str("").is_err());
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

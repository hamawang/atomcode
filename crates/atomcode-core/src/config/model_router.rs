//! Multi-model hybrid routing configuration.
//!
//! Routes user messages to different LLM providers based on complexity analysis.
//! Simple queries go to fast/cheap models; complex reasoning tasks go to powerful models.

use serde::{Deserialize, Serialize};

/// Runtime state for the model router (not persisted to config).
#[derive(Debug, Clone, Default)]
pub struct ModelRouterState {
    /// Whether auto-routing is currently enabled.
    /// Can be toggled by `/model auto` command.
    pub auto_routing_enabled: bool,
    /// Manual override: user explicitly switched to this provider.
    /// When set, auto-routing is bypassed until cleared.
    pub manual_override: Option<String>,
    /// Manual override model name.
    pub manual_override_model: Option<String>,
}

impl ModelRouterState {
    /// Create a new state from config defaults.
    pub fn from_config(config: &ModelRouterConfig) -> Self {
        Self {
            auto_routing_enabled: config.enabled,
            manual_override: None,
            manual_override_model: None,
        }
    }

    /// Set manual override (user switched model).
    pub fn set_manual_override(&mut self, provider: String, model: Option<String>) {
        self.manual_override = Some(provider);
        self.manual_override_model = model;
    }

    /// Clear manual override and restore auto-routing.
    pub fn clear_manual_override(&mut self) {
        self.manual_override = None;
        self.manual_override_model = None;
    }

    /// Check if auto-routing should be applied.
    pub fn should_auto_route(&self) -> bool {
        self.auto_routing_enabled && self.manual_override.is_none()
    }

    /// Get the effective provider (manual override takes precedence).
    pub fn effective_provider(&self) -> Option<(&str, Option<&str>)> {
        self.manual_override.as_deref().map(|p| {
            (p, self.manual_override_model.as_deref())
        })
    }
}

/// Configuration for the multi-model router.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ModelRouterConfig {
    /// Master switch: when false, always use the default provider.
    #[serde(default = "default_true")]
    pub enabled: bool,

    /// Route definitions keyed by name.
    #[serde(default)]
    pub routes: Vec<RouteRule>,

    /// Complexity thresholds for classification.
    #[serde(default)]
    pub thresholds: ComplexityThresholds,

    /// Fallback provider name when no route matches or route provider is unavailable.
    /// If unset, falls back to the global `default_provider`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fallback_provider: Option<String>,
}

/// A single routing rule that maps a task category to a provider.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RouteRule {
    /// Rule name (e.g., "simple_qa", "code_gen", "complex_reasoning").
    pub name: String,
    /// Task category this rule handles.
    pub category: TaskCategory,
    /// Provider name to use for this category.
    pub provider: String,
    /// Optional model override (uses provider's default model if unset).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
    /// Cost score (1=cheapest, 10=most expensive). Default 5.
    #[serde(default = "default_score")]
    pub cost_score: u8,
    /// Speed score (1=slowest, 10=fastest). Default 5.
    #[serde(default = "default_score")]
    pub speed_score: u8,
    /// Quality score (1=lowest, 10=highest). Default 5.
    #[serde(default = "default_score")]
    pub quality_score: u8,
    /// Reason why this model is recommended for this category.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub recommendation_reason: Option<String>,
}

fn default_score() -> u8 {
    5
}

/// Task categories for routing decisions.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TaskCategory {
    /// Simple questions, greetings, short lookups.
    SimpleQa,
    /// Code generation, editing, refactoring.
    CodeGen,
    /// Complex multi-step reasoning, architecture design.
    ComplexReasoning,
}

/// Thresholds for complexity analysis.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ComplexityThresholds {
    /// Message length (chars) below which is considered "short".
    #[serde(default = "default_short_message_threshold")]
    pub short_message_threshold: usize,
    /// Message length (chars) above which is considered "long".
    #[serde(default = "default_long_message_threshold")]
    pub long_message_threshold: usize,
    /// Number of tool calls that indicates complex interaction.
    #[serde(default = "default_tool_call_threshold")]
    pub tool_call_threshold: usize,
    /// Weight for message length in complexity score (0.0-1.0).
    #[serde(default = "default_length_weight")]
    pub length_weight: f64,
    /// Weight for tool call count in complexity score (0.0-1.0).
    #[serde(default = "default_tool_weight")]
    pub tool_weight: f64,
    /// Weight for keyword analysis in complexity score (0.0-1.0).
    #[serde(default = "default_keyword_weight")]
    pub keyword_weight: f64,
    /// Score threshold for simple QA (below this = simple).
    #[serde(default = "default_simple_threshold")]
    pub simple_threshold: f64,
    /// Score threshold for complex reasoning (above this = complex).
    #[serde(default = "default_complex_threshold")]
    pub complex_threshold: f64,
}

impl Default for ModelRouterConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            routes: default_routes(),
            thresholds: ComplexityThresholds::default(),
            fallback_provider: None,
        }
    }
}

impl Default for ComplexityThresholds {
    fn default() -> Self {
        Self {
            short_message_threshold: default_short_message_threshold(),
            long_message_threshold: default_long_message_threshold(),
            tool_call_threshold: default_tool_call_threshold(),
            length_weight: default_length_weight(),
            tool_weight: default_tool_weight(),
            keyword_weight: default_keyword_weight(),
            simple_threshold: default_simple_threshold(),
            complex_threshold: default_complex_threshold(),
        }
    }
}

fn default_true() -> bool {
    true
}

fn default_short_message_threshold() -> usize {
    100
}

fn default_long_message_threshold() -> usize {
    500
}

fn default_tool_call_threshold() -> usize {
    3
}

fn default_length_weight() -> f64 {
    0.3
}

fn default_tool_weight() -> f64 {
    0.3
}

fn default_keyword_weight() -> f64 {
    0.4
}

fn default_simple_threshold() -> f64 {
    0.3
}

fn default_complex_threshold() -> f64 {
    0.7
}

fn default_routes() -> Vec<RouteRule> {
    vec![
        RouteRule {
            name: "simple_qa".to_string(),
            category: TaskCategory::SimpleQa,
            provider: "openai".to_string(),
            model: Some("gpt-4o-mini".to_string()),
            cost_score: 2,
            speed_score: 9,
            quality_score: 6,
            recommendation_reason: Some("简单问答任务，使用高性价比的轻量模型，响应速度快".to_string()),
        },
        RouteRule {
            name: "code_gen".to_string(),
            category: TaskCategory::CodeGen,
            provider: "claude".to_string(),
            model: Some("claude-sonnet-4-20250514".to_string()),
            cost_score: 6,
            speed_score: 6,
            quality_score: 9,
            recommendation_reason: Some("代码生成任务，Claude 在代码理解和生成方面表现优秀".to_string()),
        },
        RouteRule {
            name: "complex_reasoning".to_string(),
            category: TaskCategory::ComplexReasoning,
            provider: "openai".to_string(),
            model: Some("gpt-4o".to_string()),
            cost_score: 8,
            speed_score: 4,
            quality_score: 9,
            recommendation_reason: Some("复杂推理任务，需要强大的逻辑分析和多步骤推理能力".to_string()),
        },
    ]
}

/// Complexity analysis result.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum ComplexityLevel {
    /// Simple query — use fast/cheap model.
    Simple,
    /// Code-related task — use code-specialized model.
    Code,
    /// Complex reasoning — use powerful model.
    Complex,
}

/// Analyze message complexity and return a score between 0.0 and 1.0.
///
/// Factors:
/// - Message length (short = simple, long = complex)
/// - Tool call history (few = simple, many = complex)
/// - Keyword analysis (code keywords = code task)
pub fn analyze_complexity(
    message: &str,
    tool_call_count: usize,
    thresholds: &ComplexityThresholds,
) -> f64 {
    let length_score = compute_length_score(message.len(), thresholds);
    let tool_score = compute_tool_score(tool_call_count, thresholds);
    let keyword_score = compute_keyword_score(message);

    let total_weight = thresholds.length_weight + thresholds.tool_weight + thresholds.keyword_weight;
    if total_weight == 0.0 {
        return 0.5; // neutral if all weights are zero
    }

    (length_score * thresholds.length_weight
        + tool_score * thresholds.tool_weight
        + keyword_score * thresholds.keyword_weight)
        / total_weight
}

/// Compute a 0.0-1.0 score based on message length.
fn compute_length_score(len: usize, thresholds: &ComplexityThresholds) -> f64 {
    if len <= thresholds.short_message_threshold {
        0.1
    } else if len >= thresholds.long_message_threshold {
        0.9
    } else {
        // Linear interpolation between short and long thresholds
        let range = thresholds.long_message_threshold - thresholds.short_message_threshold;
        let position = len - thresholds.short_message_threshold;
        0.1 + 0.8 * (position as f64 / range as f64)
    }
}

/// Compute a 0.0-1.0 score based on tool call count.
fn compute_tool_score(tool_calls: usize, thresholds: &ComplexityThresholds) -> f64 {
    if tool_calls == 0 {
        0.1
    } else if tool_calls >= thresholds.tool_call_threshold {
        0.9
    } else {
        0.1 + 0.8 * (tool_calls as f64 / thresholds.tool_call_threshold as f64)
    }
}

/// Code-related keywords that indicate a code generation task.
///
/// Matching strategy: uses `str::contains` for intentional fuzzy matching.
/// This provides good recall for mixed-language and informal input at the cost
/// of occasional false positives (e.g. "classification" contains "class").
/// The weighted scoring system ensures individual false positives have minimal
/// impact on the overall routing decision.
const CODE_KEYWORDS: &[&str] = &[
    // English
    "function", "fn ", "def ", "class ", "struct ", "enum ", "impl ",
    "trait ", "interface ", "module ", "import ", "export ",
    "const ", "let ", "var ", "mut ", "async ", "await ",
    "return ", "if ", "else ", "for ", "while ", "match ",
    "switch ", "case ", "break ", "continue ",
    "public ", "private ", "protected ", "static ",
    "void ", "int ", "string ", "bool ", "float ", "double ",
    "error", "result", "option", "unwrap", "expect",
    "test", "assert", "mock", "debug",
    "cargo", "npm", "pip", "make", "cmake",
    "git", "docker", "kubernetes", "k8s",
    "api", "http", "json", "yaml", "toml",
    "sql", "query", "database", "table",
    "refactor", "implement", "fix", "bug", "compile",
    "rust", "python", "javascript", "typescript", "golang",
    // Chinese (代码相关)
    "函数", "方法", "类", "结构体", "枚举", "接口", "模块",
    "导入", "导出", "变量", "常量", "异步", "返回",
    "循环", "条件", "判断", "匹配", "断言", "调试",
    "编译", "构建", "部署", "运行", "测试", "修复",
    "重构", "实现", "优化", "代码", "程序", "算法",
    "数据库", "查询", "配置", "日志", "错误",
    "依赖", "框架", "插件", "服务", "组件",
];

/// General / conversational keywords that indicate a simple QA task.
const SIMPLE_KEYWORDS: &[&str] = &[
    // English
    "hello", "hi", "hey", "thanks", "thank", "please",
    "what is", "who is", "how to", "can you",
    "explain", "tell me", "help", "meaning",
    "weather", "time", "date", "joke",
    // Chinese (简单对话)
    "你好", "嗨", "谢谢", "请问", "帮忙",
    "是什么", "是谁", "怎么做", "能不能",
    "解释", "告诉我", "帮助", "含义",
    "天气", "时间", "日期", "笑话",
];

/// Complex reasoning keywords.
const COMPLEX_KEYWORDS: &[&str] = &[
    // English
    "architecture", "design", "strategy", "trade-off", "tradeoff",
    "compare", "evaluate", "analyze", "optimize", "performance",
    "security", "scalability", "reliability", "availability",
    "migration", "refactor", "system", "distributed",
    "algorithm", "data structure", "complexity",
    "proof", "theorem", "mathematical",
    // Chinese (复杂推理)
    "架构", "设计", "策略", "权衡", "对比",
    "评估", "分析", "优化", "性能", "效率",
    "安全", "可扩展", "可靠性", "可用性",
    "迁移", "重构", "分布式", "系统",
    "算法", "数据结构", "复杂度",
    "证明", "数学", "推理",
];

/// Compute a 0.0-1.0 score based on keyword analysis.
/// Returns higher scores for code-related content.
fn compute_keyword_score(message: &str) -> f64 {
    let lower = message.to_lowercase();

    let code_hits = CODE_KEYWORDS.iter().filter(|kw| lower.contains(**kw)).count();
    let simple_hits = SIMPLE_KEYWORDS.iter().filter(|kw| lower.contains(**kw)).count();
    let complex_hits = COMPLEX_KEYWORDS.iter().filter(|kw| lower.contains(**kw)).count();

    let total_hits = code_hits + simple_hits + complex_hits;
    if total_hits == 0 {
        return 0.5; // neutral when no keywords match
    }

    // Weighted average: code=0.7, complex=0.9, simple=0.2
    let weighted = (code_hits as f64 * 0.7 + complex_hits as f64 * 0.9 + simple_hits as f64 * 0.2)
        / total_hits as f64;

    weighted.clamp(0.0, 1.0)
}

/// Classify a message into a complexity level based on the computed score.
pub fn classify_complexity(score: f64, thresholds: &ComplexityThresholds) -> ComplexityLevel {
    if score <= thresholds.simple_threshold {
        ComplexityLevel::Simple
    } else if score >= thresholds.complex_threshold {
        ComplexityLevel::Complex
    } else {
        ComplexityLevel::Code
    }
}

/// Resolve the provider name for a given complexity level.
pub fn resolve_provider<'a>(
    level: ComplexityLevel,
    routes: &'a [RouteRule],
    fallback: Option<&'a str>,
) -> Option<(&'a str, Option<&'a str>)> {
    let category = match level {
        ComplexityLevel::Simple => TaskCategory::SimpleQa,
        ComplexityLevel::Code => TaskCategory::CodeGen,
        ComplexityLevel::Complex => TaskCategory::ComplexReasoning,
    };

    routes
        .iter()
        .find(|r| r.category == category && !r.provider.is_empty())
        .map(|r| (r.provider.as_str(), r.model.as_deref()))
        .or_else(|| fallback.map(|f| (f, None)))
}

/// Resolve the provider with full details (scores, reason).
fn resolve_provider_full<'a>(
    level: ComplexityLevel,
    routes: &'a [RouteRule],
    fallback: Option<&'a str>,
) -> Option<(&'a str, Option<&'a str>, u8, u8, u8, Option<&'a str>)> {
    let category = match level {
        ComplexityLevel::Simple => TaskCategory::SimpleQa,
        ComplexityLevel::Code => TaskCategory::CodeGen,
        ComplexityLevel::Complex => TaskCategory::ComplexReasoning,
    };

    routes
        .iter()
        .find(|r| r.category == category && !r.provider.is_empty())
        .map(|r| (
            r.provider.as_str(),
            r.model.as_deref(),
            r.cost_score,
            r.speed_score,
            r.quality_score,
            r.recommendation_reason.as_deref(),
        ))
        .or_else(|| fallback.map(|f| (f, None, 5, 5, 5, None)))
}

/// Summary information about a model for display.
#[derive(Debug, Clone)]
pub struct ModelInfo {
    /// Rule name.
    pub name: String,
    /// Task category.
    pub category: TaskCategory,
    /// Provider name.
    pub provider: String,
    /// Model name.
    pub model: String,
    /// Cost score (1=cheapest, 10=most expensive).
    pub cost_score: u8,
    /// Speed score (1=slowest, 10=fastest).
    pub speed_score: u8,
    /// Quality score (1=lowest, 10=highest).
    pub quality_score: u8,
    /// Recommendation reason.
    pub reason: Option<String>,
}

/// List all configured models with their scores.
pub fn list_models(config: &ModelRouterConfig) -> Vec<ModelInfo> {
    config.routes.iter().map(|r| ModelInfo {
        name: r.name.clone(),
        category: r.category,
        provider: r.provider.clone(),
        model: r.model.clone().unwrap_or_else(|| "(default)".to_string()),
        cost_score: r.cost_score,
        speed_score: r.speed_score,
        quality_score: r.quality_score,
        reason: r.recommendation_reason.clone(),
    }).collect()
}

/// Format a score bar for display (e.g., "###-----" for 3/10).
fn format_score_bar(score: u8, width: usize) -> String {
    let filled = (score as usize * width) / 10;
    let empty = width - filled;
    format!("{}{}", "#".repeat(filled), "-".repeat(empty))
}

/// Format model recommendation for display.
pub fn format_recommendation(decision: &RoutingDecision) -> String {
    let mut out = String::new();

    let level_str = match decision.level {
        ComplexityLevel::Simple => "简单问答",
        ComplexityLevel::Code => "代码生成",
        ComplexityLevel::Complex => "复杂推理",
    };

    out.push_str(&format!("  任务类型: {} (复杂度: {:.2})\n", level_str, decision.score));

    if let Some(provider) = decision.provider_name {
        let model = decision.model_override.unwrap_or("(default)");
        out.push_str(&format!("  推荐模型: {} / {}\n", provider, model));
    }

    out.push_str(&format!("  成本: {} ({}/10)\n", format_score_bar(decision.cost_score, 10), decision.cost_score));
    out.push_str(&format!("  速度: {} ({}/10)\n", format_score_bar(decision.speed_score, 10), decision.speed_score));
    out.push_str(&format!("  质量: {} ({}/10)\n", format_score_bar(decision.quality_score, 10), decision.quality_score));

    if let Some(reason) = decision.recommendation_reason {
        out.push_str(&format!("  理由: {}\n", reason));
    }

    out
}

/// Format all models for display.
pub fn format_model_list(config: &ModelRouterConfig) -> String {
    let models = list_models(config);
    if models.is_empty() {
        return "  没有配置路由规则。\n".to_string();
    }

    let mut out = String::from("  可用模型路由:\n\n");
    for m in &models {
        let category_str = match m.category {
            TaskCategory::SimpleQa => "简单问答",
            TaskCategory::CodeGen => "代码生成",
            TaskCategory::ComplexReasoning => "复杂推理",
        };
        out.push_str(&format!("  [{}] {} / {}\n", category_str, m.provider, m.model));
        out.push_str(&format!("    成本: {} 速度: {} 质量: {}\n",
            format_score_bar(m.cost_score, 6),
            format_score_bar(m.speed_score, 6),
            format_score_bar(m.quality_score, 6),
        ));
        if let Some(reason) = &m.reason {
            out.push_str(&format!("    {}\n", reason));
        }
        out.push('\n');
    }

    out.push_str(&format!("  自动路由: {}\n", if config.enabled { "已启用" } else { "已禁用" }));
    out
}

/// The result of a routing decision.
#[derive(Debug, Clone, PartialEq)]
pub struct RoutingDecision<'a> {
    /// Classified complexity level.
    pub level: ComplexityLevel,
    /// Raw complexity score (0.0-1.0).
    pub score: f64,
    /// Resolved provider name, or None if no route matched and no fallback.
    pub provider_name: Option<&'a str>,
    /// Optional model override from the matched route.
    pub model_override: Option<&'a str>,
    /// Why this model was recommended.
    pub recommendation_reason: Option<&'a str>,
    /// Cost score (1=cheapest, 10=most expensive).
    pub cost_score: u8,
    /// Speed score (1=slowest, 10=fastest).
    pub speed_score: u8,
    /// Quality score (1=lowest, 10=highest).
    pub quality_score: u8,
}

/// Full routing decision: analyze message, classify, and select provider.
pub fn route_message<'a>(
    message: &str,
    tool_call_count: usize,
    config: &'a ModelRouterConfig,
) -> Option<RoutingDecision<'a>> {
    if !config.enabled {
        return None;
    }

    let score = analyze_complexity(message, tool_call_count, &config.thresholds);
    let level = classify_complexity(score, &config.thresholds);
    let provider = resolve_provider_full(level, &config.routes, config.fallback_provider.as_deref());

    provider.map(|(name, model, cost, speed, quality, reason)| RoutingDecision {
        level,
        score,
        provider_name: Some(name),
        model_override: model,
        recommendation_reason: reason,
        cost_score: cost,
        speed_score: speed,
        quality_score: quality,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_complexity_thresholds_default() {
        let t = ComplexityThresholds::default();
        assert_eq!(t.short_message_threshold, 100);
        assert_eq!(t.long_message_threshold, 500);
        assert_eq!(t.tool_call_threshold, 3);
    }

    #[test]
    fn test_length_score_short() {
        let t = ComplexityThresholds::default();
        let score = compute_length_score(50, &t);
        assert!((score - 0.1).abs() < 0.01);
    }

    #[test]
    fn test_length_score_long() {
        let t = ComplexityThresholds::default();
        let score = compute_length_score(600, &t);
        assert!((score - 0.9).abs() < 0.01);
    }

    #[test]
    fn test_length_score_mid() {
        let t = ComplexityThresholds::default();
        let score = compute_length_score(300, &t);
        assert!(score > 0.3 && score < 0.7);
    }

    #[test]
    fn test_tool_score_zero() {
        let t = ComplexityThresholds::default();
        let score = compute_tool_score(0, &t);
        assert!((score - 0.1).abs() < 0.01);
    }

    #[test]
    fn test_tool_score_high() {
        let t = ComplexityThresholds::default();
        let score = compute_tool_score(5, &t);
        assert!((score - 0.9).abs() < 0.01);
    }

    #[test]
    fn test_keyword_score_code() {
        let score = compute_keyword_score("implement a function that parses JSON");
        assert!(score > 0.5, "code keywords should score > 0.5, got {}", score);
    }

    #[test]
    fn test_keyword_score_simple() {
        let score = compute_keyword_score("hello, what is the meaning of life?");
        assert!(score < 0.5, "simple keywords should score < 0.5, got {}", score);
    }

    #[test]
    fn test_keyword_score_neutral() {
        let score = compute_keyword_score("the quick brown fox");
        assert!((score - 0.5).abs() < 0.01, "neutral message should score ~0.5, got {}", score);
    }

    #[test]
    fn test_keyword_score_chinese_code() {
        let score = compute_keyword_score("实现一个函数来解析JSON配置");
        assert!(score > 0.5, "Chinese code keywords should score > 0.5, got {}", score);
    }

    #[test]
    fn test_keyword_score_chinese_simple() {
        let score = compute_keyword_score("你好，请问今天天气怎么样？");
        assert!(score < 0.5, "Chinese simple keywords should score < 0.5, got {}", score);
    }

    #[test]
    fn test_keyword_score_chinese_complex() {
        let score = compute_keyword_score("分析这个分布式架构的性能和可靠性权衡");
        assert!(score > 0.5, "Chinese complex keywords should score > 0.5, got {}", score);
    }

    #[test]
    fn test_classify_simple() {
        let t = ComplexityThresholds::default();
        assert_eq!(classify_complexity(0.1, &t), ComplexityLevel::Simple);
        assert_eq!(classify_complexity(0.2, &t), ComplexityLevel::Simple);
    }

    #[test]
    fn test_classify_code() {
        let t = ComplexityThresholds::default();
        assert_eq!(classify_complexity(0.5, &t), ComplexityLevel::Code);
    }

    #[test]
    fn test_classify_complex() {
        let t = ComplexityThresholds::default();
        assert_eq!(classify_complexity(0.8, &t), ComplexityLevel::Complex);
        assert_eq!(classify_complexity(1.0, &t), ComplexityLevel::Complex);
    }

    #[test]
    fn test_analyze_complexity_simple() {
        let t = ComplexityThresholds::default();
        let score = analyze_complexity("hi", 0, &t);
        assert!(score < 0.3, "simple message should score < 0.3, got {}", score);
    }

    #[test]
    fn test_analyze_complexity_code() {
        let t = ComplexityThresholds::default();
        let score = analyze_complexity(
            "implement a new function in Rust that parses TOML config files",
            1,
            &t,
        );
        assert!(score > 0.3, "code message should score > 0.3, got {}", score);
    }

    #[test]
    fn test_analyze_complexity_complex() {
        let t = ComplexityThresholds::default();
        let score = analyze_complexity(
            "design a distributed architecture for our system with scalability and reliability trade-offs",
            5,
            &t,
        );
        assert!(score > 0.5, "complex message should score > 0.5, got {}", score);
    }

    #[test]
    fn test_resolve_provider_found() {
        let routes = vec![
            RouteRule {
                name: "simple_qa".to_string(),
                category: TaskCategory::SimpleQa,
                provider: "ollama".to_string(),
                model: Some("llama3".to_string()),
                cost_score: 2,
                speed_score: 8,
                quality_score: 6,
                recommendation_reason: Some("test reason".to_string()),
            },
            RouteRule {
                name: "code_gen".to_string(),
                category: TaskCategory::CodeGen,
                provider: "claude".to_string(),
                model: None,
                cost_score: 6,
                speed_score: 6,
                quality_score: 9,
                recommendation_reason: None,
            },
        ];
        let result = resolve_provider(ComplexityLevel::Simple, &routes, None);
        assert_eq!(result, Some(("ollama", Some("llama3"))));
    }

    #[test]
    fn test_resolve_provider_fallback() {
        let routes = vec![];
        let result = resolve_provider(ComplexityLevel::Simple, &routes, Some("openai"));
        assert_eq!(result, Some(("openai", None)));
    }

    #[test]
    fn test_resolve_provider_empty_route() {
        let routes = vec![RouteRule {
            name: "simple_qa".to_string(),
            category: TaskCategory::SimpleQa,
            provider: String::new(),
            model: None,
            cost_score: 5,
            speed_score: 5,
            quality_score: 5,
            recommendation_reason: None,
        }];
        let result = resolve_provider(ComplexityLevel::Simple, &routes, Some("fallback"));
        assert_eq!(result, Some(("fallback", None)));
    }

    #[test]
    fn test_route_message_disabled() {
        let config = ModelRouterConfig {
            enabled: false,
            ..Default::default()
        };
        let result = route_message("hello", 0, &config);
        assert!(result.is_none());
    }

    #[test]
    fn test_route_message_enabled() {
        let config = ModelRouterConfig {
            enabled: true,
            routes: vec![
                RouteRule {
                    name: "simple_qa".to_string(),
                    category: TaskCategory::SimpleQa,
                    provider: "ollama".to_string(),
                    model: None,
                    cost_score: 2,
                    speed_score: 9,
                    quality_score: 5,
                    recommendation_reason: None,
                },
            ],
            fallback_provider: Some("openai".to_string()),
            ..Default::default()
        };
        let result = route_message("hi", 0, &config);
        assert!(result.is_some());
        let decision = result.unwrap();
        assert_eq!(decision.level, ComplexityLevel::Simple);
        assert_eq!(decision.provider_name, Some("ollama"));
        assert_eq!(decision.model_override, None);
    }

    #[test]
    fn test_routing_decision_fields() {
        let config = ModelRouterConfig {
            enabled: true,
            routes: vec![
                RouteRule {
                    name: "simple_qa".to_string(),
                    category: TaskCategory::SimpleQa,
                    provider: "ollama".to_string(),
                    model: Some("llama3".to_string()),
                    cost_score: 2,
                    speed_score: 9,
                    quality_score: 5,
                    recommendation_reason: Some("fast model".to_string()),
                },
            ],
            fallback_provider: Some("openai".to_string()),
            ..Default::default()
        };
        let decision = route_message("hi", 0, &config).unwrap();
        assert_eq!(decision.level, ComplexityLevel::Simple);
        assert_eq!(decision.provider_name, Some("ollama"));
        assert_eq!(decision.model_override, Some("llama3"));
        assert_eq!(decision.recommendation_reason, Some("fast model"));
        assert_eq!(decision.cost_score, 2);
        assert_eq!(decision.speed_score, 9);
        assert_eq!(decision.quality_score, 5);
    }

    #[test]
    fn test_routing_decision_fallback() {
        let config = ModelRouterConfig {
            enabled: true,
            routes: vec![],
            fallback_provider: Some("openai".to_string()),
            ..Default::default()
        };
        let decision = route_message("hi", 0, &config).unwrap();
        assert_eq!(decision.provider_name, Some("openai"));
        assert_eq!(decision.model_override, None);
    }

    #[test]
    fn test_config_deserialization() {
        let toml_str = r#"
            enabled = true
            fallback_provider = "openai"

            [[routes]]
            name = "simple_qa"
            category = "simple_qa"
            provider = "ollama"
            model = "llama3"

            [[routes]]
            name = "code_gen"
            category = "code_gen"
            provider = "claude"

            [[routes]]
            name = "complex_reasoning"
            category = "complex_reasoning"
            provider = "openai"
            model = "gpt-4o"

            [thresholds]
            short_message_threshold = 50
            long_message_threshold = 300
            simple_threshold = 0.25
            complex_threshold = 0.75
        "#;
        let config: ModelRouterConfig = toml::from_str(toml_str).unwrap();
        assert!(config.enabled);
        assert_eq!(config.routes.len(), 3);
        assert_eq!(config.routes[0].provider, "ollama");
        assert_eq!(config.routes[0].model.as_deref(), Some("llama3"));
        assert_eq!(config.thresholds.short_message_threshold, 50);
        assert_eq!(config.thresholds.simple_threshold, 0.25);
        assert_eq!(config.fallback_provider.as_deref(), Some("openai"));
        // New fields should have default scores
        assert_eq!(config.routes[0].cost_score, 5);
        assert_eq!(config.routes[0].speed_score, 5);
        assert_eq!(config.routes[0].quality_score, 5);
    }

    #[test]
    fn test_config_deserialization_with_scores() {
        let toml_str = r#"
            enabled = true

            [[routes]]
            name = "simple_qa"
            category = "simple_qa"
            provider = "ollama"
            model = "llama3"
            cost_score = 2
            speed_score = 9
            quality_score = 6
            recommendation_reason = "Fast and cheap"

            [thresholds]
        "#;
        let config: ModelRouterConfig = toml::from_str(toml_str).unwrap();
        assert_eq!(config.routes[0].cost_score, 2);
        assert_eq!(config.routes[0].speed_score, 9);
        assert_eq!(config.routes[0].quality_score, 6);
        assert_eq!(config.routes[0].recommendation_reason.as_deref(), Some("Fast and cheap"));
    }
}

#[cfg(test)]
mod router_state_tests {
    use super::*;

    #[test]
    fn test_state_from_config() {
        let config = ModelRouterConfig {
            enabled: true,
            ..Default::default()
        };
        let state = ModelRouterState::from_config(&config);
        assert!(state.auto_routing_enabled);
        assert!(state.manual_override.is_none());
    }

    #[test]
    fn test_state_manual_override() {
        let config = ModelRouterConfig::default();
        let mut state = ModelRouterState::from_config(&config);

        state.set_manual_override("claude".to_string(), Some("claude-sonnet".to_string()));
        assert_eq!(state.manual_override.as_deref(), Some("claude"));
        assert_eq!(state.manual_override_model.as_deref(), Some("claude-sonnet"));
        assert!(!state.should_auto_route());

        let (provider, model) = state.effective_provider().unwrap();
        assert_eq!(provider, "claude");
        assert_eq!(model, Some("claude-sonnet"));
    }

    #[test]
    fn test_state_clear_override() {
        let config = ModelRouterConfig {
            enabled: true,
            ..Default::default()
        };
        let mut state = ModelRouterState::from_config(&config);

        state.set_manual_override("claude".to_string(), None);
        assert!(!state.should_auto_route());

        state.clear_manual_override();
        assert!(state.should_auto_route());
        assert!(state.effective_provider().is_none());
    }

    #[test]
    fn test_state_auto_routing_disabled() {
        let config = ModelRouterConfig {
            enabled: false,
            ..Default::default()
        };
        let state = ModelRouterState::from_config(&config);
        assert!(!state.auto_routing_enabled);
        assert!(!state.should_auto_route());
    }
}

#[cfg(test)]
mod display_tests {
    use super::*;

    #[test]
    fn test_list_models() {
        let config = ModelRouterConfig::default();
        let models = list_models(&config);
        assert_eq!(models.len(), 3);
        assert_eq!(models[0].name, "simple_qa");
        assert_eq!(models[0].provider, "openai");
        assert_eq!(models[0].cost_score, 2);
    }

    #[test]
    fn test_list_models_empty() {
        let config = ModelRouterConfig {
            routes: vec![],
            ..Default::default()
        };
        let models = list_models(&config);
        assert!(models.is_empty());
    }

    #[test]
    fn test_format_score_bar() {
        assert_eq!(format_score_bar(0, 10), "----------");
        assert_eq!(format_score_bar(10, 10), "##########");
        assert_eq!(format_score_bar(5, 10), "#####-----");
        // 3/10 * 6 = 1.8, truncated to 1
        assert_eq!(format_score_bar(3, 6), "#-----");
        assert_eq!(format_score_bar(8, 6), "####--");
    }

    #[test]
    fn test_format_recommendation() {
        let decision = RoutingDecision {
            level: ComplexityLevel::Code,
            score: 0.55,
            provider_name: Some("claude"),
            model_override: Some("claude-sonnet"),
            recommendation_reason: Some("Good for code"),
            cost_score: 6,
            speed_score: 7,
            quality_score: 9,
        };
        let text = format_recommendation(&decision);
        assert!(text.contains("代码生成"));
        assert!(text.contains("0.55"));
        assert!(text.contains("claude / claude-sonnet"));
        assert!(text.contains("Good for code"));
        assert!(text.contains("6/10"));
    }

    #[test]
    fn test_format_model_list() {
        let config = ModelRouterConfig::default();
        let text = format_model_list(&config);
        assert!(text.contains("简单问答"));
        assert!(text.contains("代码生成"));
        assert!(text.contains("复杂推理"));
        assert!(text.contains("已禁用")); // default is disabled
    }

    #[test]
    fn test_format_model_list_empty() {
        let config = ModelRouterConfig {
            routes: vec![],
            ..Default::default()
        };
        let text = format_model_list(&config);
        assert!(text.contains("没有配置路由规则"));
    }
}

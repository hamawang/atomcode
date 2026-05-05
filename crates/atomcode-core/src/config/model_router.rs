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
/// Matching strategy:
/// - Short English keywords (<=4 chars) and high-frequency generic words
///   use word-boundary matching to avoid false positives like "latest"
///   matching "test" or "prefix" matching "fix".
/// - Longer / specific English keywords use plain `contains`.
/// - Chinese keywords always use `contains` (no word boundaries in CJK).
const CODE_KEYWORDS: &[CodeKeyword] = &[
    // --- High-frequency generic words: boundary-aware matching ---
    CodeKeyword::new("test", true),     // would match "latest", "contest", etc.
    CodeKeyword::new("fix", true),      // would match "prefix", "fixture", etc.
    CodeKeyword::new("error", true),    // would match "terrorise", "errored"
    CodeKeyword::new("git", true),      // would match "digital", "digit"
    CodeKeyword::new("api", true),      // would match "rapid", "typing"
    CodeKeyword::new("config", true),   // would match "reconfiguration"
    CodeKeyword::new("make", true),     // would match "maker", "remake"
    CodeKeyword::new("mock", true),     // would match "mockery", "smock"
    CodeKeyword::new("debug", true),    // would match "debugging"
    CodeKeyword::new("result", true),   // would match "resulting"
    CodeKeyword::new("option", true),   // would match "optional"
    CodeKeyword::new("return", true),   // would match "returning"
    CodeKeyword::new("query", true),    // would match "querying"
    CodeKeyword::new("table", true),    // would match "tablet"
    CodeKeyword::new("module", true),   // would match "module's"
    CodeKeyword::new("break", true),    // would match "breaking"
    CodeKeyword::new("match", true),    // would match "matched"
    CodeKeyword::new("http", true),     // would match "https"
    CodeKeyword::new("json", true),     // would match "jsonify"
    CodeKeyword::new("yaml", true),     // boundary-aware
    CodeKeyword::new("toml", true),     // boundary-aware

    // --- Language keywords with trailing space: already boundary-safe ---
    CodeKeyword::new("fn ", false),
    CodeKeyword::new("def ", false),
    CodeKeyword::new("class ", false),
    CodeKeyword::new("struct ", false),
    CodeKeyword::new("enum ", false),
    CodeKeyword::new("impl ", false),
    CodeKeyword::new("trait ", false),
    CodeKeyword::new("interface ", false),
    CodeKeyword::new("import ", false),
    CodeKeyword::new("export ", false),
    CodeKeyword::new("const ", false),
    CodeKeyword::new("let ", false),
    CodeKeyword::new("var ", false),
    CodeKeyword::new("mut ", false),
    CodeKeyword::new("async ", false),
    CodeKeyword::new("await ", false),
    CodeKeyword::new("if ", false),
    CodeKeyword::new("else ", false),
    CodeKeyword::new("for ", false),
    CodeKeyword::new("while ", false),
    CodeKeyword::new("switch ", false),
    CodeKeyword::new("case ", false),
    CodeKeyword::new("continue ", false),
    CodeKeyword::new("public ", false),
    CodeKeyword::new("private ", false),
    CodeKeyword::new("protected ", false),
    CodeKeyword::new("static ", false),
    CodeKeyword::new("void ", false),
    CodeKeyword::new("int ", false),
    CodeKeyword::new("string ", false),
    CodeKeyword::new("bool ", false),
    CodeKeyword::new("float ", false),
    CodeKeyword::new("double ", false),

    // --- Longer English keywords: plain contains is safe ---
    CodeKeyword::new("function", false),
    CodeKeyword::new("unwrap", false),
    CodeKeyword::new("expect", false),
    CodeKeyword::new("assert", false),
    CodeKeyword::new("cargo", false),
    CodeKeyword::new("npm", false),
    CodeKeyword::new("pip", false),
    CodeKeyword::new("cmake", false),
    CodeKeyword::new("docker", false),
    CodeKeyword::new("kubernetes", false),
    CodeKeyword::new("k8s", false),
    CodeKeyword::new("sql", false),
    CodeKeyword::new("database", false),
    CodeKeyword::new("implement", false),
    CodeKeyword::new("bug", false),
    CodeKeyword::new("compile", false),
    CodeKeyword::new("rust", false),
    CodeKeyword::new("python", false),
    CodeKeyword::new("javascript", false),
    CodeKeyword::new("typescript", false),
    CodeKeyword::new("golang", false),

    // --- Chinese keywords: always plain contains ---
    CodeKeyword::new("函数", false),
    CodeKeyword::new("方法", false),
    CodeKeyword::new("类", false),
    CodeKeyword::new("结构体", false),
    CodeKeyword::new("枚举", false),
    CodeKeyword::new("接口", false),
    CodeKeyword::new("模块", false),
    CodeKeyword::new("导入", false),
    CodeKeyword::new("导出", false),
    CodeKeyword::new("变量", false),
    CodeKeyword::new("常量", false),
    CodeKeyword::new("异步", false),
    CodeKeyword::new("返回", false),
    CodeKeyword::new("循环", false),
    CodeKeyword::new("条件", false),
    CodeKeyword::new("判断", false),
    CodeKeyword::new("匹配", false),
    CodeKeyword::new("断言", false),
    CodeKeyword::new("调试", false),
    CodeKeyword::new("编译", false),
    CodeKeyword::new("构建", false),
    CodeKeyword::new("部署", false),
    CodeKeyword::new("运行", false),
    CodeKeyword::new("测试", false),
    CodeKeyword::new("修复", false),
    CodeKeyword::new("实现", false),
    CodeKeyword::new("代码", false),
    CodeKeyword::new("程序", false),
    CodeKeyword::new("算法", false),
    CodeKeyword::new("数据库", false),
    CodeKeyword::new("查询", false),
    CodeKeyword::new("配置", false),
    CodeKeyword::new("日志", false),
    CodeKeyword::new("错误", false),
    CodeKeyword::new("依赖", false),
    CodeKeyword::new("框架", false),
    CodeKeyword::new("插件", false),
    CodeKeyword::new("服务", false),
    CodeKeyword::new("组件", false),
];

/// A keyword entry with optional boundary-aware matching.
#[derive(Debug, Clone, Copy)]
struct CodeKeyword {
    text: &'static str,
    /// When true, only match at word boundaries (avoids substring false positives).
    boundary: bool,
}

impl CodeKeyword {
    const fn new(text: &'static str, boundary: bool) -> Self {
        Self { text, boundary }
    }
}

/// General / conversational keywords that indicate a simple QA task.
const SIMPLE_KEYWORDS: &[CodeKeyword] = &[
    // English — multi-word phrases are already boundary-safe
    CodeKeyword::new("hello", false),
    CodeKeyword::new("hi", true),     // short, boundary-aware
    CodeKeyword::new("hey", false),
    CodeKeyword::new("thanks", false),
    CodeKeyword::new("thank", false),
    CodeKeyword::new("please", false),
    CodeKeyword::new("what is", false),
    CodeKeyword::new("who is", false),
    CodeKeyword::new("how to", false),
    CodeKeyword::new("can you", false),
    CodeKeyword::new("explain", false),
    CodeKeyword::new("tell me", false),
    CodeKeyword::new("help", false),
    CodeKeyword::new("meaning", false),
    CodeKeyword::new("weather", false),
    CodeKeyword::new("time", true),   // boundary-aware: "timeout" is not conversational
    CodeKeyword::new("date", false),
    CodeKeyword::new("joke", false),
    // Chinese (简单对话)
    CodeKeyword::new("你好", false),
    CodeKeyword::new("嗨", false),
    CodeKeyword::new("谢谢", false),
    CodeKeyword::new("请问", false),
    CodeKeyword::new("帮忙", false),
    CodeKeyword::new("是什么", false),
    CodeKeyword::new("是谁", false),
    CodeKeyword::new("怎么做", false),
    CodeKeyword::new("能不能", false),
    CodeKeyword::new("解释", false),
    CodeKeyword::new("告诉我", false),
    CodeKeyword::new("帮助", false),
    CodeKeyword::new("含义", false),
    CodeKeyword::new("天气", false),
    CodeKeyword::new("时间", false),
    CodeKeyword::new("日期", false),
    CodeKeyword::new("笑话", false),
];

/// Complex reasoning keywords.
const COMPLEX_KEYWORDS: &[CodeKeyword] = &[
    // English — removed duplicates with CODE_KEYWORDS:
    //   "refactor" (was in both), "optimize" (was in both),
    //   "performance" (was in both), "algorithm" (was in both)
    CodeKeyword::new("architecture", false),
    CodeKeyword::new("design", false),
    CodeKeyword::new("strategy", false),
    CodeKeyword::new("trade-off", false),
    CodeKeyword::new("tradeoff", false),
    CodeKeyword::new("compare", false),
    CodeKeyword::new("evaluate", false),
    CodeKeyword::new("analyze", false),
    CodeKeyword::new("security", false),
    CodeKeyword::new("scalability", false),
    CodeKeyword::new("reliability", false),
    CodeKeyword::new("availability", false),
    CodeKeyword::new("migration", false),
    CodeKeyword::new("system", false),
    CodeKeyword::new("distributed", false),
    CodeKeyword::new("data structure", false),
    CodeKeyword::new("complexity", false),
    CodeKeyword::new("proof", false),
    CodeKeyword::new("theorem", false),
    CodeKeyword::new("mathematical", false),
    // Chinese (复杂推理) — removed duplicates with CODE_KEYWORDS:
    //   "重构" (was in both), "优化" (was in both),
    //   "性能" (was in both), "算法" (was in both)
    CodeKeyword::new("架构", false),
    CodeKeyword::new("设计", false),
    CodeKeyword::new("策略", false),
    CodeKeyword::new("权衡", false),
    CodeKeyword::new("对比", false),
    CodeKeyword::new("评估", false),
    CodeKeyword::new("分析", false),
    CodeKeyword::new("效率", false),
    CodeKeyword::new("安全", false),
    CodeKeyword::new("可扩展", false),
    CodeKeyword::new("可靠性", false),
    CodeKeyword::new("可用性", false),
    CodeKeyword::new("迁移", false),
    CodeKeyword::new("分布式", false),
    CodeKeyword::new("系统", false),
    CodeKeyword::new("数据结构", false),
    CodeKeyword::new("复杂度", false),
    CodeKeyword::new("证明", false),
    CodeKeyword::new("数学", false),
    CodeKeyword::new("推理", false),
];

/// Check if a keyword match occurs at a word boundary.
///
/// A word boundary means the character immediately before and after the match
/// is NOT an ASCII alphanumeric or underscore. This prevents "test" from
/// matching inside "latest" or "contest".
fn is_word_boundary(message: &str, keyword: &str) -> bool {
    if let Some(start) = message.find(keyword) {
        let end = start + keyword.len();
        let before_ok = start == 0
            || !message.as_bytes()[start - 1].is_ascii_alphanumeric()
                && message.as_bytes()[start - 1] != b'_';
        let after_ok = end >= message.len()
            || !message.as_bytes()[end].is_ascii_alphanumeric()
                && message.as_bytes()[end] != b'_';
        before_ok && after_ok
    } else {
        false
    }
}

/// Check if a keyword is present in the message, respecting boundary rules.
fn keyword_matches(message: &str, kw: &CodeKeyword) -> bool {
    if kw.boundary {
        is_word_boundary(message, kw.text)
    } else {
        message.contains(kw.text)
    }
}

/// Detect structural features that indicate code-related content.
///
/// Looks for:
/// - Fenced code blocks (``` ... ```)
/// - Inline code (`...`)
/// - File paths (e.g., src/main.rs, /usr/bin/foo, ~/config.toml)
/// - Command-line snippets (e.g., $ command, # command, cargo build)
/// - Variable assignments with types (e.g., `let x: Type`)
fn detect_structural_code_features(message: &str) -> f64 {
    let mut score: f64 = 0.0;

    // Fenced code blocks (triple backtick)
    if message.contains("```") {
        score += 0.3;
    }

    // Inline code (single backtick pairs)
    let backtick_count = message.chars().filter(|&c| c == '`').count();
    if backtick_count >= 2 {
        score += 0.15;
    }

    // File path patterns: ends with common code extensions
    let code_extensions = [
        ".rs", ".py", ".js", ".ts", ".jsx", ".tsx", ".go", ".java", ".c", ".cpp",
        ".h", ".hpp", ".cs", ".rb", ".php", ".swift", ".kt", ".scala", ".sh",
        ".toml", ".yaml", ".yml", ".json", ".xml", ".html", ".css", ".sql",
        ".vue", ".svelte", ".dart", ".lua", ".r", ".m",
    ];
    for ext in &code_extensions {
        if message.contains(ext) {
            score += 0.15;
            break; // only count once
        }
    }

    // Unix/Windows path patterns
    let has_path = message.contains("/src/")
        || message.contains("/usr/")
        || message.contains("/home/")
        || message.contains("/etc/")
        || message.contains("~/")
        || message.contains("\\src\\")
        || message.contains("\\Users\\");
    if has_path {
        score += 0.1;
    }

    // Command-line patterns: lines starting with $ or #, or common CLI tools
    let has_cli = message.lines().any(|line| {
        let trimmed = line.trim();
        trimmed.starts_with("$ ")
            || trimmed.starts_with("# ")
            || trimmed.starts_with(">>> ")
    });
    if has_cli {
        score += 0.15;
    }

    // Type annotations (Rust/TypeScript style `: Type`)
    let has_type_annot = message.contains(": &str")
        || message.contains(": String")
        || message.contains(": usize")
        || message.contains(": i32")
        || message.contains(": bool")
        || message.contains(": Option<")
        || message.contains(": Result<")
        || message.contains(": Vec<");
    if has_type_annot {
        score += 0.1;
    }

    score.min(0.4) // cap structural bonus at 0.4
}

/// Compute a 0.0-1.0 score based on keyword analysis and structural features.
/// Returns higher scores for code-related content.
fn compute_keyword_score(message: &str) -> f64 {
    let lower = message.to_lowercase();

    let code_hits = CODE_KEYWORDS.iter().filter(|kw| keyword_matches(&lower, kw)).count();
    let simple_hits = SIMPLE_KEYWORDS.iter().filter(|kw| keyword_matches(&lower, kw)).count();
    let complex_hits = COMPLEX_KEYWORDS.iter().filter(|kw| keyword_matches(&lower, kw)).count();

    let total_hits = code_hits + simple_hits + complex_hits;

    // Structural features bonus (code blocks, paths, CLI patterns)
    let structural_bonus = detect_structural_code_features(message);

    if total_hits == 0 {
        // No keyword hits — rely on structural features alone
        return (0.5 + structural_bonus).clamp(0.0, 1.0);
    }

    // Weighted average: code=0.7, complex=0.9, simple=0.2
    let keyword_score = (code_hits as f64 * 0.7 + complex_hits as f64 * 0.9 + simple_hits as f64 * 0.2)
        / total_hits as f64;

    // Blend keyword score with structural bonus
    (keyword_score + structural_bonus).clamp(0.0, 1.0)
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

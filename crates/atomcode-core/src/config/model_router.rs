//! Multi-model hybrid routing configuration.
//!
//! Routes user messages to different LLM providers based on complexity analysis.
//! Simple queries go to fast/cheap models; complex reasoning tasks go to powerful models.
//!
//! # Subagent Semantic Routing
//!
//! Uses a cheap/fast model (e.g., deepseek, mimo) as a "subagent" to analyze
//! the user's intent and recommend the best model. This provides more nuanced
//! routing than pure keyword/complexity analysis.

use std::collections::HashMap;
use std::time::{Duration, Instant};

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

    /// Subagent router configuration. When enabled, uses a cheap model
    /// to semantically analyze user intent and recommend the best model.
    #[serde(default)]
    pub subagent_router: SubagentRouterConfig,
}

/// Configuration for the subagent semantic router.
///
/// The subagent uses a cheap/fast model to analyze user messages and recommend
/// the optimal model based on semantic understanding rather than just keywords.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SubagentRouterConfig {
    /// Master switch for subagent routing. When false, falls back to rule-based routing.
    #[serde(default = "default_false")]
    pub enabled: bool,

    /// Provider name for the subagent model (e.g., "deepseek", "openai").
    #[serde(default = "default_subagent_provider")]
    pub provider: String,

    /// Model name for the subagent (e.g., "deepseek-chat", "gpt-4o-mini").
    /// Should be a cheap, fast model.
    #[serde(default = "default_subagent_model")]
    pub model: String,

    /// Timeout for subagent routing decision. Falls back to rule-based if exceeded.
    #[serde(default = "default_subagent_timeout_ms")]
    pub timeout_ms: u64,

    /// Cache configuration for routing decisions.
    #[serde(default)]
    pub cache: RoutingCacheConfig,
}

impl Default for SubagentRouterConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            provider: default_subagent_provider(),
            model: default_subagent_model(),
            timeout_ms: default_subagent_timeout_ms(),
            cache: RoutingCacheConfig::default(),
        }
    }
}

/// Configuration for the routing decision cache.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RoutingCacheConfig {
    /// Maximum number of cached routing decisions.
    #[serde(default = "default_cache_max_entries")]
    pub max_entries: usize,

    /// Time-to-live for cached entries in seconds.
    #[serde(default = "default_cache_ttl_secs")]
    pub ttl_secs: u64,

    /// Similarity threshold for cache hits (0.0-1.0).
    /// Messages with similarity above this threshold reuse cached results.
    #[serde(default = "default_similarity_threshold")]
    pub similarity_threshold: f64,
}

impl Default for RoutingCacheConfig {
    fn default() -> Self {
        Self {
            max_entries: default_cache_max_entries(),
            ttl_secs: default_cache_ttl_secs(),
            similarity_threshold: default_similarity_threshold(),
        }
    }
}

/// Runtime cache for routing decisions.
///
/// Caches subagent routing results to avoid redundant LLM calls for similar messages.
#[derive(Debug)]
pub struct RoutingCache {
    /// Cached routing entries keyed by message hash.
    entries: HashMap<u64, CachedRoutingEntry>,
    /// Maximum number of entries.
    max_entries: usize,
    /// TTL duration.
    ttl: Duration,
}

/// A single cached routing entry.
#[derive(Debug, Clone)]
struct CachedRoutingEntry {
    /// The routing decision result.
    decision: SubagentRoutingDecision,
    /// When this entry was created.
    created_at: Instant,
}

/// The result of a subagent routing decision.
#[derive(Debug, Clone, PartialEq)]
pub struct SubagentRoutingDecision {
    /// Recommended provider name.
    pub provider: String,
    /// Recommended model name.
    pub model: String,
    /// Task category determined by the subagent.
    pub category: TaskCategory,
    /// Reasoning from the subagent about why this model was chosen.
    pub reason: String,
    /// Confidence score (0.0-1.0).
    pub confidence: f64,
}

impl RoutingCache {
    /// Create a new routing cache with the given configuration.
    pub fn new(config: &RoutingCacheConfig) -> Self {
        Self {
            entries: HashMap::new(),
            max_entries: config.max_entries,
            ttl: Duration::from_secs(config.ttl_secs),
        }
    }

    /// Look up a cached routing decision for the given message.
    ///
    /// Returns `None` if no cache hit or entry has expired.
    /// Also performs opportunistic cleanup of expired entries on each access.
    pub fn get(&mut self, message_hash: u64) -> Option<SubagentRoutingDecision> {
        // Opportunistic cleanup: remove expired entries on every access
        self.cleanup_expired();

        self.entries.get(&message_hash).and_then(|entry| {
            if entry.created_at.elapsed() < self.ttl {
                Some(entry.decision.clone())
            } else {
                None // Expired
            }
        })
    }

    /// Insert a routing decision into the cache.
    pub fn insert(&mut self, message_hash: u64, decision: SubagentRoutingDecision) {
        // Evict oldest entries if at capacity
        if self.entries.len() >= self.max_entries {
            self.evict_oldest();
        }

        self.entries.insert(
            message_hash,
            CachedRoutingEntry {
                decision,
                created_at: Instant::now(),
            },
        );
    }

    /// Clear all cached entries.
    pub fn clear(&mut self) {
        self.entries.clear();
    }

    /// Get the current number of cached entries.
    pub fn len(&self) -> usize {
        self.entries.len()
    }

    /// Check if the cache is empty.
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// Evict the oldest entry from the cache.
    fn evict_oldest(&mut self) {
        if let Some(oldest_key) = self
            .entries
            .iter()
            .min_by_key(|(_, entry)| entry.created_at)
            .map(|(key, _)| *key)
        {
            self.entries.remove(&oldest_key);
        }
    }

    /// Remove expired entries from the cache.
    pub fn cleanup_expired(&mut self) {
        let now = Instant::now();
        self.entries
            .retain(|_, entry| now.duration_since(entry.created_at) < self.ttl);
    }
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
            subagent_router: SubagentRouterConfig::default(),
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

fn default_false() -> bool {
    false
}

fn default_true() -> bool {
    true
}

fn default_subagent_provider() -> String {
    "deepseek".to_string()
}

fn default_subagent_model() -> String {
    "deepseek-chat".to_string()
}

fn default_subagent_timeout_ms() -> u64 {
    2000
}

fn default_cache_max_entries() -> usize {
    100
}

fn default_cache_ttl_secs() -> u64 {
    300 // 5 minutes
}

fn default_similarity_threshold() -> f64 {
    0.8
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
///
/// Scans ALL occurrences of `keyword` in `message` — returns `true` if any
/// occurrence is at a word boundary.
fn is_word_boundary(message: &str, keyword: &str) -> bool {
    let msg_bytes = message.as_bytes();
    let kw_len = keyword.len();

    if kw_len == 0 || kw_len > message.len() {
        return false;
    }

    let mut start = 0;
    while start <= message.len() - kw_len {
        // Find the next occurrence of keyword starting at `start`
        let found = match message[start..].find(keyword) {
            Some(offset) => start + offset,
            None => break,
        };

        let end = found + kw_len;
        let before_ok = found == 0
            || (!msg_bytes[found - 1].is_ascii_alphanumeric() && msg_bytes[found - 1] != b'_');
        let after_ok = end >= message.len()
            || (!msg_bytes[end].is_ascii_alphanumeric() && msg_bytes[end] != b'_');

        if before_ok && after_ok {
            return true;
        }

        start = found + 1;
    }

    false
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

/// Owned version of `RoutingDecision` — strings are heap-allocated, no lifetime needed.
///
/// Used by `HybridRoutingResult::RuleBased` to avoid `String::leak()` memory leaks.
#[derive(Debug, Clone, PartialEq)]
pub struct OwnedRoutingDecision {
    /// Classified complexity level.
    pub level: ComplexityLevel,
    /// Raw complexity score (0.0-1.0).
    pub score: f64,
    /// Resolved provider name, or None if no route matched and no fallback.
    pub provider_name: Option<String>,
    /// Optional model override from the matched route.
    pub model_override: Option<String>,
    /// Why this model was recommended.
    pub recommendation_reason: Option<String>,
    /// Cost score (1=cheapest, 10=most expensive).
    pub cost_score: u8,
    /// Speed score (1=slowest, 10=fastest).
    pub speed_score: u8,
    /// Quality score (1=lowest, 10=highest).
    pub quality_score: u8,
}

impl<'a> From<RoutingDecision<'a>> for OwnedRoutingDecision {
    fn from(d: RoutingDecision<'a>) -> Self {
        Self {
            level: d.level,
            score: d.score,
            provider_name: d.provider_name.map(|s| s.to_string()),
            model_override: d.model_override.map(|s| s.to_string()),
            recommendation_reason: d.recommendation_reason.map(|s| s.to_string()),
            cost_score: d.cost_score,
            speed_score: d.speed_score,
            quality_score: d.quality_score,
        }
    }
}

/// Subagent semantic router.
///
/// Uses a cheap/fast model to analyze user intent and recommend the best model.
/// Falls back to rule-based routing on failure or timeout.
pub struct SubagentRouter {
    /// Configuration for the subagent router.
    config: SubagentRouterConfig,
    /// Cache for routing decisions.
    cache: RoutingCache,
}

impl SubagentRouter {
    /// Create a new subagent router with the given configuration.
    pub fn new(config: SubagentRouterConfig) -> Self {
        let cache = RoutingCache::new(&config.cache);
        Self { config, cache }
    }

    /// Check if subagent routing is enabled.
    pub fn is_enabled(&self) -> bool {
        self.config.enabled
    }

    /// Get the subagent provider name.
    pub fn provider(&self) -> &str {
        &self.config.provider
    }

    /// Get the subagent model name.
    pub fn model(&self) -> &str {
        &self.config.model
    }

    /// Get the timeout duration.
    pub fn timeout(&self) -> Duration {
        Duration::from_millis(self.config.timeout_ms)
    }

    /// Normalize a message for cache key generation.
    ///
    /// Strips leading/trailing whitespace, collapses internal whitespace to single spaces,
    /// and lowercases the text. This ensures similar messages produce the same cache key.
    fn normalize_for_cache(message: &str) -> String {
        message
            .trim()
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ")
            .to_lowercase()
    }

    /// Compute a hash for message content (for cache key).
    ///
    /// Normalizes the message first (lowercase, collapse whitespace) so that
    /// similar messages (different casing, extra spaces) hit the same cache entry.
    pub fn hash_message(message: &str) -> u64 {
        use std::collections::hash_map::DefaultHasher;
        use std::hash::{Hash, Hasher};

        let normalized = Self::normalize_for_cache(message);
        let mut hasher = DefaultHasher::new();
        normalized.hash(&mut hasher);
        hasher.finish()
    }

    /// Look up a cached routing decision.
    pub fn cached_decision(&mut self, message: &str) -> Option<SubagentRoutingDecision> {
        let hash = Self::hash_message(message);
        self.cache.get(hash)
    }

    /// Cache a routing decision.
    pub fn cache_decision(&mut self, message: &str, decision: SubagentRoutingDecision) {
        let hash = Self::hash_message(message);
        self.cache.insert(hash, decision);
    }

    /// Get the cache size.
    pub fn cache_size(&self) -> usize {
        self.cache.len()
    }

    /// Clear the routing cache.
    pub fn clear_cache(&mut self) {
        self.cache.clear();
    }

    /// Build the system prompt for the subagent.
    ///
    /// This prompt instructs the subagent to analyze the user's message
    /// and recommend the best model based on task complexity.
    pub fn build_subagent_prompt(&self) -> String {
        r#"You are a routing assistant. Analyze the user's message and determine:
1. Task category: simple_qa, code_gen, or complex_reasoning
2. Recommended provider and model
3. Confidence level (0.0-1.0)
4. Brief reasoning

Respond in JSON format:
{
  "category": "simple_qa" | "code_gen" | "complex_reasoning",
  "provider": "provider_name",
  "model": "model_name",
  "confidence": 0.0-1.0,
  "reason": "brief explanation"
}

Guidelines:
- simple_qa: Simple questions, greetings, short lookups, general knowledge
- code_gen: Code generation, editing, debugging, refactoring, implementation
- complex_reasoning: Architecture design, system analysis, complex multi-step tasks

Available providers and models:
- openai/gpt-4o-mini: Fast, cheap, good for simple tasks
- openai/gpt-4o: Powerful, good for complex reasoning
- claude/claude-sonnet-4-20250514: Excellent for code tasks
- deepseek/deepseek-chat: Good balance of cost and quality

Choose the most cost-effective model that can handle the task well."#
            .to_string()
    }

    /// Build the user prompt for the subagent.
    pub fn build_user_prompt(&self, message: &str) -> String {
        format!("Analyze this message and recommend a model:\n\n{}", message)
    }

    /// Parse the subagent's response into a routing decision.
    ///
    /// Returns `None` if the response cannot be parsed.
    pub fn parse_response(&self, response: &str) -> Option<SubagentRoutingDecision> {
        // Try to parse JSON response
        let parsed: serde_json::Value = serde_json::from_str(response).ok()?;

        let category = match parsed.get("category")?.as_str()? {
            "simple_qa" => TaskCategory::SimpleQa,
            "code_gen" => TaskCategory::CodeGen,
            "complex_reasoning" => TaskCategory::ComplexReasoning,
            _ => return None,
        };

        let provider = parsed.get("provider")?.as_str()?.to_string();
        let model = parsed.get("model")?.as_str()?.to_string();
        let confidence = parsed.get("confidence")?.as_f64().unwrap_or(0.5);
        let reason = parsed
            .get("reason")
            .and_then(|r| r.as_str())
            .unwrap_or("No reason provided")
            .to_string();

        Some(SubagentRoutingDecision {
            provider,
            model,
            category,
            reason,
            confidence,
        })
    }

    /// Check if a cached result is valid for the given message.
    ///
    /// Uses simple text similarity (could be enhanced with more sophisticated NLP).
    pub fn is_similar_enough(&self, cached_message: &str, new_message: &str) -> bool {
        // Simple similarity: check if messages share significant common substrings
        // For production, consider using more sophisticated similarity metrics
        let similarity = compute_text_similarity(cached_message, new_message);
        similarity >= self.config.cache.similarity_threshold
    }

    /// Get cache statistics.
    pub fn cache_stats(&self) -> (usize, usize) {
        (self.cache.len(), self.config.cache.max_entries)
    }
}

/// Compute simple text similarity between two strings.
///
/// Returns a value between 0.0 (completely different) and 1.0 (identical).
/// Uses a combination of length ratio and common character ratio.
fn compute_text_similarity(a: &str, b: &str) -> f64 {
    if a == b {
        return 1.0;
    }

    let a_len = a.len();
    let b_len = b.len();

    if a_len == 0 || b_len == 0 {
        return 0.0;
    }

    // Length similarity
    let len_ratio = if a_len > b_len {
        b_len as f64 / a_len as f64
    } else {
        a_len as f64 / b_len as f64
    };

    // Character frequency similarity
    let mut a_chars = HashMap::new();
    let mut b_chars = HashMap::new();

    for c in a.chars() {
        *a_chars.entry(c).or_insert(0) += 1;
    }
    for c in b.chars() {
        *b_chars.entry(c).or_insert(0) += 1;
    }

    let common_chars: usize = a_chars
        .iter()
        .filter_map(|(c, &count)| {
            b_chars.get(c).map(|&b_count| count.min(b_count))
        })
        .sum();

    let total_chars = a_len + b_len;
    let char_similarity = (2 * common_chars) as f64 / total_chars as f64;

    // Weighted combination
    0.4 * len_ratio + 0.6 * char_similarity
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

/// Hybrid routing decision that combines subagent and rule-based routing.
#[derive(Debug, Clone)]
pub enum HybridRoutingResult {
    /// Subagent provided a routing decision.
    Subagent(SubagentRoutingDecision),
    /// Fallback to rule-based routing (owned strings, no memory leak).
    RuleBased(OwnedRoutingDecision),
    /// No routing decision available.
    None,
}

/// Hybrid router that combines subagent semantic routing with rule-based fallback.
///
/// Routing strategy:
/// 1. Check cache for similar messages
/// 2. If subagent enabled, try subagent routing (with timeout)
/// 3. If subagent fails or times out, fall back to rule-based routing
pub struct HybridRouter {
    /// Subagent router for semantic analysis.
    subagent: Option<SubagentRouter>,
    /// Rule-based router configuration.
    config: ModelRouterConfig,
}

impl HybridRouter {
    /// Create a new hybrid router.
    pub fn new(config: ModelRouterConfig) -> Self {
        let subagent = if config.subagent_router.enabled {
            Some(SubagentRouter::new(config.subagent_router.clone()))
        } else {
            None
        };

        Self { subagent, config }
    }

    /// Check if subagent routing is enabled.
    pub fn has_subagent(&self) -> bool {
        self.subagent.is_some()
    }

    /// Get the subagent router reference.
    pub fn subagent(&self) -> Option<&SubagentRouter> {
        self.subagent.as_ref()
    }

    /// Get mutable reference to the subagent router.
    pub fn subagent_mut(&mut self) -> Option<&mut SubagentRouter> {
        self.subagent.as_mut()
    }

    /// Route a message using the hybrid strategy.
    ///
    /// This is a synchronous method that returns immediately. The actual subagent
    /// LLM call should be made externally, and the result passed to `apply_subagent_result`.
    pub fn route_sync(&mut self, message: &str, tool_call_count: usize) -> HybridRoutingResult {
        // 1. Check cache if subagent is available
        if let Some(ref mut subagent) = self.subagent {
            if let Some(cached) = subagent.cached_decision(message) {
                return HybridRoutingResult::Subagent(cached);
            }
        }

        // 2. Fall back to rule-based routing
        if let Some(decision) = route_message(message, tool_call_count, &self.config) {
            // Convert to owned RoutingDecision (no String::leak — strings are properly owned)
            HybridRoutingResult::RuleBased(OwnedRoutingDecision::from(decision))
        } else {
            HybridRoutingResult::None
        }
    }

    /// Apply a subagent routing result to the cache.
    pub fn apply_subagent_result(&mut self, message: &str, decision: SubagentRoutingDecision) {
        if let Some(ref mut subagent) = self.subagent {
            subagent.cache_decision(message, decision);
        }
    }

    /// Get the subagent prompt for a message.
    pub fn subagent_prompt(&self, message: &str) -> Option<(String, String)> {
        self.subagent
            .as_ref()
            .map(|s| (s.build_subagent_prompt(), s.build_user_prompt(message)))
    }

    /// Parse a subagent response.
    pub fn parse_subagent_response(&self, response: &str) -> Option<SubagentRoutingDecision> {
        self.subagent
            .as_ref()
            .and_then(|s| s.parse_response(response))
    }

    /// Get cache statistics.
    pub fn cache_stats(&self) -> Option<(usize, usize)> {
        self.subagent.as_ref().map(|s| s.cache_stats())
    }

    /// Clear the routing cache.
    pub fn clear_cache(&mut self) {
        if let Some(ref mut subagent) = self.subagent {
            subagent.clear_cache();
        }
    }

    /// Get the fallback provider for subagent routing.
    pub fn fallback_provider(&self) -> Option<&str> {
        self.config.fallback_provider.as_deref()
    }

    /// Get the subagent timeout duration.
    pub fn subagent_timeout(&self) -> Option<Duration> {
        self.subagent.as_ref().map(|s| s.timeout())
    }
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

#[cfg(test)]
mod subagent_router_tests {
    use super::*;

    #[test]
    fn test_subagent_router_config_default() {
        let config = SubagentRouterConfig::default();
        assert!(!config.enabled);
        assert_eq!(config.provider, "deepseek");
        assert_eq!(config.model, "deepseek-chat");
        assert_eq!(config.timeout_ms, 2000);
        assert_eq!(config.cache.max_entries, 100);
        assert_eq!(config.cache.ttl_secs, 300);
        assert!((config.cache.similarity_threshold - 0.8).abs() < 0.01);
    }

    #[test]
    fn test_routing_cache_config_default() {
        let config = RoutingCacheConfig::default();
        assert_eq!(config.max_entries, 100);
        assert_eq!(config.ttl_secs, 300);
        assert!((config.similarity_threshold - 0.8).abs() < 0.01);
    }

    #[test]
    fn test_routing_cache_insert_and_get() {
        let config = RoutingCacheConfig {
            max_entries: 10,
            ttl_secs: 60,
            similarity_threshold: 0.8,
        };
        let mut cache = RoutingCache::new(&config);

        let decision = SubagentRoutingDecision {
            provider: "deepseek".to_string(),
            model: "deepseek-chat".to_string(),
            category: TaskCategory::CodeGen,
            reason: "Code task".to_string(),
            confidence: 0.9,
        };

        cache.insert(12345, decision.clone());
        assert_eq!(cache.len(), 1);

        let cached = cache.get(12345);
        assert_eq!(cached, Some(decision));
    }

    #[test]
    fn test_routing_cache_miss() {
        let config = RoutingCacheConfig::default();
        let mut cache = RoutingCache::new(&config);

        let result = cache.get(12345);
        assert_eq!(result, None);
    }

    #[test]
    fn test_routing_cache_eviction() {
        let config = RoutingCacheConfig {
            max_entries: 2,
            ttl_secs: 60,
            similarity_threshold: 0.8,
        };
        let mut cache = RoutingCache::new(&config);

        let decision1 = SubagentRoutingDecision {
            provider: "deepseek".to_string(),
            model: "deepseek-chat".to_string(),
            category: TaskCategory::SimpleQa,
            reason: "Simple task".to_string(),
            confidence: 0.8,
        };

        let decision2 = SubagentRoutingDecision {
            provider: "openai".to_string(),
            model: "gpt-4o".to_string(),
            category: TaskCategory::ComplexReasoning,
            reason: "Complex task".to_string(),
            confidence: 0.9,
        };

        let decision3 = SubagentRoutingDecision {
            provider: "claude".to_string(),
            model: "claude-sonnet".to_string(),
            category: TaskCategory::CodeGen,
            reason: "Code task".to_string(),
            confidence: 0.85,
        };

        cache.insert(1, decision1);
        cache.insert(2, decision2);
        assert_eq!(cache.len(), 2);

        // Insert third item, should evict oldest
        cache.insert(3, decision3);
        assert_eq!(cache.len(), 2);

        // First item should be evicted
        assert_eq!(cache.get(1), None);
        assert!(cache.get(2).is_some());
        assert!(cache.get(3).is_some());
    }

    #[test]
    fn test_routing_cache_clear() {
        let config = RoutingCacheConfig::default();
        let mut cache = RoutingCache::new(&config);

        let decision = SubagentRoutingDecision {
            provider: "deepseek".to_string(),
            model: "deepseek-chat".to_string(),
            category: TaskCategory::SimpleQa,
            reason: "Simple task".to_string(),
            confidence: 0.8,
        };

        cache.insert(12345, decision);
        assert_eq!(cache.len(), 1);

        cache.clear();
        assert_eq!(cache.len(), 0);
        assert!(cache.is_empty());
    }

    #[test]
    fn test_subagent_router_new() {
        let config = SubagentRouterConfig {
            enabled: true,
            provider: "deepseek".to_string(),
            model: "deepseek-chat".to_string(),
            timeout_ms: 2000,
            cache: RoutingCacheConfig::default(),
        };

        let router = SubagentRouter::new(config);
        assert!(router.is_enabled());
        assert_eq!(router.provider(), "deepseek");
        assert_eq!(router.model(), "deepseek-chat");
        assert_eq!(router.timeout(), Duration::from_millis(2000));
    }

    #[test]
    fn test_subagent_router_hash_message() {
        let hash1 = SubagentRouter::hash_message("hello world");
        let hash2 = SubagentRouter::hash_message("hello world");
        let hash3 = SubagentRouter::hash_message("different message");

        assert_eq!(hash1, hash2);
        assert_ne!(hash1, hash3);
    }

    #[test]
    fn test_subagent_router_cache() {
        let config = SubagentRouterConfig::default();
        let mut router = SubagentRouter::new(config);

        let decision = SubagentRoutingDecision {
            provider: "deepseek".to_string(),
            model: "deepseek-chat".to_string(),
            category: TaskCategory::CodeGen,
            reason: "Code task".to_string(),
            confidence: 0.9,
        };

        router.cache_decision("test message", decision.clone());
        let cached = router.cached_decision("test message");
        assert_eq!(cached, Some(decision));
    }

    #[test]
    fn test_subagent_router_build_prompt() {
        let config = SubagentRouterConfig::default();
        let router = SubagentRouter::new(config);

        let system_prompt = router.build_subagent_prompt();
        assert!(system_prompt.contains("routing assistant"));
        assert!(system_prompt.contains("JSON"));

        let user_prompt = router.build_user_prompt("test message");
        assert!(user_prompt.contains("test message"));
    }

    #[test]
    fn test_subagent_router_parse_response() {
        let config = SubagentRouterConfig::default();
        let router = SubagentRouter::new(config);

        let response = r#"{
            "category": "code_gen",
            "provider": "claude",
            "model": "claude-sonnet",
            "confidence": 0.9,
            "reason": "Code generation task"
        }"#;

        let decision = router.parse_response(response);
        assert!(decision.is_some());

        let decision = decision.unwrap();
        assert_eq!(decision.provider, "claude");
        assert_eq!(decision.model, "claude-sonnet");
        assert_eq!(decision.category, TaskCategory::CodeGen);
        assert!((decision.confidence - 0.9).abs() < 0.01);
    }

    #[test]
    fn test_subagent_router_parse_invalid_response() {
        let config = SubagentRouterConfig::default();
        let router = SubagentRouter::new(config);

        let response = "invalid json";
        let decision = router.parse_response(response);
        assert!(decision.is_none());
    }

    #[test]
    fn test_compute_text_similarity_identical() {
        let similarity = compute_text_similarity("hello", "hello");
        assert!((similarity - 1.0).abs() < 0.01);
    }

    #[test]
    fn test_compute_text_similarity_different() {
        let similarity = compute_text_similarity("hello", "world");
        // Both strings are 5 chars, so length similarity is 1.0
        // Common chars: 'o' and 'l' (2 occurrences)
        // Total chars: 5 + 5 = 10
        // Char similarity: 2*2/10 = 0.4
        // Final score: 0.4*1.0 + 0.6*0.4 = 0.64
        assert!(similarity < 0.7);
    }

    #[test]
    fn test_compute_text_similarity_similar() {
        let similarity = compute_text_similarity("hello world", "hello earth");
        assert!(similarity > 0.5);
    }

    #[test]
    fn test_hybrid_router_new() {
        let config = ModelRouterConfig {
            enabled: true,
            subagent_router: SubagentRouterConfig {
                enabled: true,
                ..Default::default()
            },
            ..Default::default()
        };

        let router = HybridRouter::new(config);
        assert!(router.has_subagent());
    }

    #[test]
    fn test_hybrid_router_new_disabled() {
        let config = ModelRouterConfig {
            enabled: true,
            subagent_router: SubagentRouterConfig {
                enabled: false,
                ..Default::default()
            },
            ..Default::default()
        };

        let router = HybridRouter::new(config);
        assert!(!router.has_subagent());
    }

    #[test]
    fn test_hybrid_router_route_sync_with_cache() {
        let config = ModelRouterConfig {
            enabled: true,
            subagent_router: SubagentRouterConfig {
                enabled: true,
                ..Default::default()
            },
            ..Default::default()
        };

        let mut router = HybridRouter::new(config);

        // Add to cache
        let decision = SubagentRoutingDecision {
            provider: "deepseek".to_string(),
            model: "deepseek-chat".to_string(),
            category: TaskCategory::CodeGen,
            reason: "Code task".to_string(),
            confidence: 0.9,
        };
        router.apply_subagent_result("test message", decision);

        // Should return cached result
        let result = router.route_sync("test message", 0);
        match result {
            HybridRoutingResult::Subagent(d) => {
                assert_eq!(d.provider, "deepseek");
                assert_eq!(d.model, "deepseek-chat");
            }
            _ => panic!("Expected Subagent result"),
        }
    }

    #[test]
    fn test_hybrid_router_route_sync_fallback() {
        let config = ModelRouterConfig {
            enabled: true,
            subagent_router: SubagentRouterConfig {
                enabled: true,
                ..Default::default()
            },
            ..Default::default()
        };

        let mut router = HybridRouter::new(config);

        // No cache, should fall back to rule-based
        let result = router.route_sync("hello", 0);
        match result {
            HybridRoutingResult::RuleBased(d) => {
                assert!(d.provider_name.is_some());
            }
            _ => panic!("Expected RuleBased result"),
        }
    }

    #[test]
    fn test_hybrid_router_parse_response() {
        let config = ModelRouterConfig {
            enabled: true,
            subagent_router: SubagentRouterConfig {
                enabled: true,
                ..Default::default()
            },
            ..Default::default()
        };

        let router = HybridRouter::new(config);

        let response = r#"{
            "category": "simple_qa",
            "provider": "openai",
            "model": "gpt-4o-mini",
            "confidence": 0.8,
            "reason": "Simple question"
        }"#;

        let decision = router.parse_subagent_response(response);
        assert!(decision.is_some());

        let decision = decision.unwrap();
        assert_eq!(decision.provider, "openai");
        assert_eq!(decision.model, "gpt-4o-mini");
    }

    #[test]
    fn test_subagent_router_config_deserialization() {
        let toml_str = r#"
            enabled = true
            provider = "deepseek"
            model = "deepseek-chat"
            timeout_ms = 2000

            [cache]
            max_entries = 50
            ttl_secs = 120
            similarity_threshold = 0.85
        "#;

        let config: SubagentRouterConfig = toml::from_str(toml_str).unwrap();
        assert!(config.enabled);
        assert_eq!(config.provider, "deepseek");
        assert_eq!(config.model, "deepseek-chat");
        assert_eq!(config.timeout_ms, 2000);
        assert_eq!(config.cache.max_entries, 50);
        assert_eq!(config.cache.ttl_secs, 120);
        assert!((config.cache.similarity_threshold - 0.85).abs() < 0.01);
    }

    #[test]
    fn test_model_router_config_with_subagent() {
        let toml_str = r#"
            enabled = true

            [subagent_router]
            enabled = true
            provider = "deepseek"
            model = "deepseek-chat"
            timeout_ms = 1500

            [subagent_router.cache]
            max_entries = 200
            ttl_secs = 600
        "#;

        let config: ModelRouterConfig = toml::from_str(toml_str).unwrap();
        assert!(config.enabled);
        assert!(config.subagent_router.enabled);
        assert_eq!(config.subagent_router.provider, "deepseek");
        assert_eq!(config.subagent_router.model, "deepseek-chat");
        assert_eq!(config.subagent_router.timeout_ms, 1500);
        assert_eq!(config.subagent_router.cache.max_entries, 200);
        assert_eq!(config.subagent_router.cache.ttl_secs, 600);
    }
}

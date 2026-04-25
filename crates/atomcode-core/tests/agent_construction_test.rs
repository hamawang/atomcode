//! AgentLoop 构造与初始化单元测试。
//!
//! 覆盖以下场景：
//! 1. 基本构造 — 使用 mock LlmProvider 创建 AgentLoop，验证返回值非空
//! 2. 工具注册表 — 验证 tool_registry 包含基本工具
//! 3. 权限存储 — 验证 permission_store 正确初始化
//! 4. 配置默认值 — 验证 Config 默认字段
//! 5. 会话对象 — 验证 conversation 正确创建
//! 6. 通道连接 — 验证 cmd_rx / event_tx channel 可用
//! 7. 环境快照 — 验证 env_snapshot 包含基本信息
//! 8. 纪律状态初始值 — 验证 discipline_state 初始状态全为零/空

use std::pin::Pin;
use std::sync::Arc;

use atomcode_core::{
    agent::{AgentCommand, AgentHandle, AgentLoop, AgentPhase},
    config::Config,
    config::provider::ProviderConfig,
    conversation::Conversation,
    provider::LlmProvider,
    stream::StreamEvent,
    tool::{ApprovalRequirement, PermissionDecision, ToolContext, ToolRegistry},
};

// ═══════════════════════════════════════════════════════════════
// Mock LlmProvider — 手动实现（避免 mockall 在集成测试中
// mock 外部 trait 时的 lifetime 兼容性问题）
// ═══════════════════════════════════════════════════════════════

struct MockLlmProvider;

#[async_trait::async_trait]
impl LlmProvider for MockLlmProvider {
    fn chat_stream(
        &self,
        _messages: &[atomcode_core::conversation::message::Message],
        _tools: Option<&[atomcode_core::tool::ToolDef]>,
    ) -> anyhow::Result<Pin<Box<dyn futures::Stream<Item = anyhow::Result<StreamEvent>> + Send>>> {
        Err(anyhow::anyhow!("mock provider - no stream"))
    }

    fn model_name(&self) -> &str {
        "test-model"
    }
}

// ═══════════════════════════════════════════════════════════════
// 测试辅助函数
// ═══════════════════════════════════════════════════════════════

fn test_config() -> Config {
    let mut providers = std::collections::HashMap::new();
    providers.insert(
        "test".to_string(),
        ProviderConfig {
            provider_type: "test".to_string(),
            api_key: Some("test-key".to_string()),
            model: "test-model".to_string(),
            base_url: None,
            system_prompt: None,
            user_agent: None,
            context_window: 128_000,
            max_tokens: None,
            thinking_type: None,
            thinking_keep: None,
            reasoning_history: None,
            ephemeral: false,
        },
    );
    Config {
        default_provider: "test".to_string(),
        default_workdir: None,
        providers,
        datalog: Default::default(),
        notifications: Default::default(),
        auto_update: false,
        reflection_cadence: 7,
    }
}

fn mock_provider() -> Box<dyn LlmProvider> {
    Box::new(MockLlmProvider)
}

fn test_tool_registry() -> ToolRegistry {
    let mut registry = ToolRegistry::new();

    registry.register(Box::new(atomcode_core::tool::read::ReadFileTool));
    registry.register(Box::new(atomcode_core::tool::write::WriteFileTool));
    registry.register(Box::new(atomcode_core::tool::edit::EditFileTool));
    registry.register(Box::new(atomcode_core::tool::bash::BashTool));
    registry.register(Box::new(atomcode_core::tool::grep::GrepTool));
    registry.register(Box::new(atomcode_core::tool::glob::GlobTool));
    registry
}

fn construct_agent_loop() -> (AgentLoop, AgentHandle) {
    let config = test_config();
    let provider = mock_provider();
    let tool_registry = test_tool_registry();
    let working_dir = std::env::temp_dir().join("agent_construction_test");
    let _ = std::fs::create_dir_all(&working_dir);
    let tool_context = ToolContext::new(working_dir.clone());
    let conversation = Conversation::new();

    AgentLoop::new(config, provider, tool_registry, tool_context, conversation)
}

// ═══════════════════════════════════════════════════════════════
// 测试 1: 基本构造 — 返回的 AgentLoop 和 AgentHandle 均非空
// ═══════════════════════════════════════════════════════════════

#[tokio::test]
async fn test_constructor_basic() {
    let (loop_, handle) = construct_agent_loop();

    assert_eq!(loop_.phase, AgentPhase::Idle);
    assert_eq!(loop_.turn_tokens, 0);
    assert_eq!(loop_.total_tokens, 0);
    assert!(loop_.turn_start.is_none());

    let _tx = &handle.cmd_tx;
    let _rx = &handle.event_rx;
}

// ═══════════════════════════════════════════════════════════════
// 测试 2: 工具注册表包含基本工具
// ═══════════════════════════════════════════════════════════════

#[tokio::test]
async fn test_tool_registry_initialized() {
    let (loop_, _) = construct_agent_loop();

    let registry = &loop_.tool_registry;

    let expected_tools = ["read_file", "write_file", "edit_file", "bash", "grep", "glob"];
    for name in &expected_tools {
        assert!(
            registry.get(name).is_some(),
            "tool_registry 应包含 '{}' 工具",
            name
        );
    }

    let defs = registry.get_definitions();
    assert!(
        defs.len() >= expected_tools.len(),
        "get_definitions 至少返回 {} 个工具定义，实际: {}",
        expected_tools.len(),
        defs.len()
    );

    for def in &defs {
        assert!(
            registry.get(def.name).is_some(),
            "definition '{}' 在 registry 中可查",
            def.name
        );
    }
}

// ═══════════════════════════════════════════════════════════════
// 测试 3: permission_store 正确初始化
// ═══════════════════════════════════════════════════════════════

#[tokio::test]
async fn test_permission_store_created() {
    let (loop_, _) = construct_agent_loop();

    let store = loop_.permission_store.read().unwrap();

    match store.check("bash", &ApprovalRequirement::AutoApprove) {
        PermissionDecision::Allow => {}
        other => panic!("AutoApprove 工具应返回 Allow，实际: {:?}", other),
    }

    match store.check(
        "bash",
        &ApprovalRequirement::RequireApproval("destructive".into()),
    ) {
        PermissionDecision::Ask(_) => {}
        other => panic!("RequireApproval 工具应返回 Ask，实际: {:?}", other),
    }
}

#[tokio::test]
async fn test_permission_store_is_shared_arc() {
    let (loop_, _) = construct_agent_loop();

    let store1 = loop_.permission_store.clone();
    let store2 = loop_.permission_store.clone();
    let r1 = store1.read().unwrap();
    let r2 = store2.read().unwrap();

    assert!(
        (&*r1 as *const atomcode_core::tool::PermissionStore)
            == (&*r2 as *const atomcode_core::tool::PermissionStore),
        "permission_store 的 Arc clone 应指向同一实例"
    );
}

// ═══════════════════════════════════════════════════════════════
// 测试 4: Config 默认值正确加载
// ═══════════════════════════════════════════════════════════════

#[tokio::test]
async fn test_config_defaults() {
    let (loop_, _) = construct_agent_loop();

    let cfg = &loop_.config;

    assert_eq!(cfg.default_provider, "test");
    assert_eq!(cfg.reflection_cadence, 7);
    assert!(!cfg.auto_update);
    assert!(cfg.datalog.enabled);

    assert!(cfg.providers.contains_key("test"));
    let p = &cfg.providers["test"];
    assert_eq!(p.model, "test-model");
    assert_eq!(p.context_window, 128_000);

    assert!(cfg.notifications.enabled);
    assert_eq!(cfg.notifications.min_duration_secs, 8);
}

#[tokio::test]
async fn test_config_default_context_window() {
    let (loop_, _) = construct_agent_loop();

    let cw = loop_.config.default_context_window();
    assert_eq!(cw, 128_000);
}

// ═══════════════════════════════════════════════════════════════
// 测试 5: conversation 对象正确创建
// ═══════════════════════════════════════════════════════════════

#[tokio::test]
async fn test_conversation_initialized() {
    let (loop_, _) = construct_agent_loop();

    let conv = &loop_.conversation;

    assert!(conv.messages.is_empty());
    assert!(conv.stream_buffer.is_none());
    assert!(conv.tool_call_buffer.is_none());
    assert!(conv.cold_summaries.is_empty());
}

#[tokio::test]
async fn test_conversation_can_add_message() {
    let (mut loop_, _) = construct_agent_loop();

    loop_.conversation.add_user_message("hello agent");
    assert_eq!(loop_.conversation.messages.len(), 1);
}

// ═══════════════════════════════════════════════════════════════
// 测试 6: cmd_rx / event_tx channel 正常工作
// ═══════════════════════════════════════════════════════════════

#[tokio::test]
async fn test_channels_connected() {
    let (_loop_, handle) = construct_agent_loop();

    handle
        .cmd_tx
        .send(AgentCommand::Shutdown)
        .expect("cmd_tx send 失败");

    let _rx = handle.event_rx;
}

#[tokio::test]
async fn test_handle_cmd_tx_accepts_all_command_variants() {
    let (loop_, handle) = construct_agent_loop();

    let commands: Vec<AgentCommand> = vec![
        AgentCommand::SendMessage("hello".into()),
        AgentCommand::Cancel,
        AgentCommand::ApproveTool,
        AgentCommand::DenyTool,
        AgentCommand::ChangeDir("/tmp".into()),
        AgentCommand::ClearConversation,
        AgentCommand::SetPlanMode(true),
        AgentCommand::Shutdown,
    ];

    for cmd in commands {
        handle.cmd_tx.send(cmd).expect("cmd_tx send 失败");
    }

    let _ = loop_;
}

// ═══════════════════════════════════════════════════════════════
// 测试 7: env_snapshot 包含基本信息
// ═══════════════════════════════════════════════════════════════

#[tokio::test]
async fn test_environment_snapshot() {
    let (loop_, _) = construct_agent_loop();

    let snap = &loop_.env_snapshot;

    let _prompt_section: String = snap.as_prompt_section();

    if let Some(git) = &snap.git {
        if let Some(branch) = &git.branch {
            assert!(!branch.is_empty());
        }
        if let Some(head) = &git.head_oneline {
            assert!(!head.is_empty());
        }
    }
}

#[tokio::test]
async fn test_environment_snapshot_non_git_dir() {
    let tmp = tempfile::tempdir().expect("创建临时目录失败");
    let config = test_config();
    let provider = mock_provider();
    let tool_registry = test_tool_registry();
    let tool_context = ToolContext::new(tmp.path().to_path_buf());
    let conversation = Conversation::new();

    let (loop_, _) =
        AgentLoop::new(config, provider, tool_registry, tool_context, conversation);

    assert!(
        loop_.env_snapshot.git.is_none(),
        "非 git 目录的 env_snapshot.git 应为 None"
    );

    assert!(
        loop_.env_snapshot.as_prompt_section().is_empty(),
        "非 git 目录的 as_prompt_section 应返回空字符串"
    );
}

// ═══════════════════════════════════════════════════════════════
// 测试 8: discipline_state 初始状态全为零/空
//
// DisciplineState 是 pub(crate)，集成测试无法直接访问其字段。
// 改为验证可观察的行为：
//   - phase == Idle
//   - turn_tokens == 0 / total_tokens == 0
//   - ctx builder 已就绪
// ═══════════════════════════════════════════════════════════════

#[tokio::test]
async fn test_discipline_state_initial() {
    let (loop_, _) = construct_agent_loop();

    assert_eq!(loop_.phase, AgentPhase::Idle);
    assert_eq!(loop_.turn_tokens, 0);
    assert_eq!(loop_.total_tokens, 0);
    assert!(loop_.turn_start.is_none());

    let _ = &loop_.turn_runner;

    let ctx_name = loop_.ctx.name();
    assert!(!ctx_name.is_empty());
    assert!(loop_.ctx.ctx_window() > 0);
}

#[tokio::test]
async fn test_initial_state_consistency() {
    let (loop_, handle) = construct_agent_loop();

    assert_eq!(loop_.phase, AgentPhase::Idle);
    assert_eq!(loop_.turn_tokens, 0);
    assert_eq!(loop_.total_tokens, 0);
    assert!(loop_.turn_start.is_none());
    assert!(loop_.conversation.messages.is_empty());
    assert!(!loop_.plan_mode);
    assert!(loop_.last_checkpoint.is_none());

    assert!(
        !handle.cmd_tx.is_closed(),
        "cmd_tx 不应在构造后立即关闭"
    );
    let _ = handle.event_rx;
}

// ═══════════════════════════════════════════════════════════════
// 补充测试: turn_runner 与 tool_registry 共享同一 Arc
// ═══════════════════════════════════════════════════════════════

#[tokio::test]
async fn test_turn_runner_shares_tool_registry() {
    let (loop_, _) = construct_agent_loop();

    let arc_ptr1 = Arc::as_ptr(&loop_.tool_registry) as *const ();
    let arc_ptr2 = Arc::as_ptr(&loop_.turn_runner.tools) as *const ();

    assert_eq!(
        arc_ptr1, arc_ptr2,
        "AgentLoop.tool_registry 和 TurnRunner.tools 应共享同一 Arc"
    );
}

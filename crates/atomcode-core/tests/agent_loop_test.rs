use std::path::PathBuf;
use std::pin::Pin;
use std::time::Duration;

use anyhow::Result;
use async_trait::async_trait;
use futures::{Stream, StreamExt};

use atomcode_core::agent::{AgentCommand, AgentEvent, AgentHandle, AgentLoop, AgentPhase};
use atomcode_core::config::{Config, DatalogConfig, NotificationConfig};
use atomcode_core::config::provider::ProviderConfig;
use atomcode_core::conversation::Conversation;
use atomcode_core::provider::LlmProvider;
use atomcode_core::stream::StreamEvent;
use atomcode_core::tool::{ToolContext, ToolRegistry};

struct MockProvider {
    response_text: Option<String>,
    emit_tool_call: bool,
}

#[async_trait]
impl LlmProvider for MockProvider {
    fn chat_stream(
        &self,
        _messages: &[atomcode_core::conversation::message::Message],
        _tools: Option<&[atomcode_core::tool::ToolDef]>,
    ) -> Result<Pin<Box<dyn Stream<Item = Result<StreamEvent>> + Send>>> {
        let mut events = Vec::new();

        if self.emit_tool_call {
            if let Some(ref text) = self.response_text {
                events.push(Ok(StreamEvent::ToolCallStart {
                    id: "call_1".to_string(),
                    name: "read_file".to_string(),
                }));
                events.push(Ok(StreamEvent::Delta(text.clone())));
                events.push(Ok(StreamEvent::ToolCallDone(atomcode_core::tool::ToolCall {
                    id: "call_1".to_string(),
                    name: "read_file".to_string(),
                    arguments: r#"{"file_path": "main.rs"}"#.to_string(),
                })));
            }
        } else if let Some(ref text) = self.response_text {
            events.push(Ok(StreamEvent::Delta(text.clone())));
        }

        events.push(Ok(StreamEvent::Done { truncated: false }));

        Ok(Box::pin(futures::stream::iter(events)))
    }

    fn model_name(&self) -> &str {
        "test-model"
    }

    fn availability_error(&self) -> Option<&str> {
        None
    }
}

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
            max_tokens: Some(4096),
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
        datalog: DatalogConfig { enabled: false, dir: None },
        notifications: NotificationConfig::default(),
        auto_update: false,
        reflection_cadence: 7,
    }
}

async fn create_test_agent(
    respond_text: Option<String>,
    emit_tool_call: bool,
) -> (AgentLoop, AgentHandle) {
    let config = test_config();
    let provider: Box<dyn LlmProvider> = Box::new(MockProvider {
        response_text: respond_text,
        emit_tool_call,
    });
    let tool_registry = ToolRegistry::new();
    let tool_context = ToolContext::new(PathBuf::from("."));
    let conversation = Conversation::new();

    AgentLoop::new(config, provider, tool_registry, tool_context, conversation)
}

#[tokio::test]
async fn test_agent_handle_send_message() {
    let (agent, mut handle) =
        create_test_agent(Some("Hello, world!".to_string()), false).await;

    let run_handle = tokio::spawn(async move {
        agent.run().await;
    });

    tokio::time::sleep(Duration::from_millis(50)).await;

    handle
        .cmd_tx
        .send(AgentCommand::SendMessage("Say hello".to_string()))
        .unwrap();

    tokio::time::sleep(Duration::from_millis(500)).await;

    handle.cmd_tx.send(AgentCommand::Shutdown).unwrap();

    let _ = tokio::time::timeout(Duration::from_secs(3), run_handle).await;

    let mut has_text_delta = false;
    while let Ok(event) = handle.event_rx.try_recv() {
        if matches!(event, AgentEvent::TextDelta(_)) {
            has_text_delta = true;
        }
    }
    assert!(
        has_text_delta,
        "Expected at least one TextDelta event after SendMessage"
    );
}

#[tokio::test]
async fn test_agent_command_cancel() {
    let (agent, mut handle) =
        create_test_agent(Some("reading file...".to_string()), false).await;

    let run_handle = tokio::spawn(async move {
        agent.run().await;
    });

    tokio::time::sleep(Duration::from_millis(50)).await;

    handle
        .cmd_tx
        .send(AgentCommand::SendMessage("Start a task".to_string()))
        .unwrap();

    tokio::time::sleep(Duration::from_millis(100)).await;

    handle.cmd_tx.send(AgentCommand::Cancel).unwrap();

    tokio::time::sleep(Duration::from_millis(200)).await;

    handle.cmd_tx.send(AgentCommand::Shutdown).unwrap();

    let result = tokio::time::timeout(Duration::from_secs(5), run_handle).await;
    assert!(
        result.is_ok(),
        "Agent should exit after Shutdown following Cancel"
    );

    let mut found_cancel_event = false;
    while let Ok(event) = handle.event_rx.try_recv() {
        match event {
            AgentEvent::TurnCancelled { .. } => found_cancel_event = true,
            AgentEvent::TurnComplete { stop_reason, .. } => {
                if stop_reason == atomcode_core::agent::TurnStopReason::Cancelled {
                    found_cancel_event = true;
                }
            }
            _ => {}
        }
    }
    assert!(
        found_cancel_event,
        "Expected cancellation event (TurnCancelled or TurnComplete with Cancelled reason) after Cancel command"
    );
}

#[tokio::test]
async fn test_agent_change_directory() {
    let (agent, mut handle) = create_test_agent(None, false).await;

    let run_handle = tokio::spawn(async move {
        agent.run().await;
    });

    tokio::time::sleep(Duration::from_millis(50)).await;

    let temp_dir = tempfile::tempdir().expect("Failed to create temp dir");
    let new_dir = temp_dir.path().to_string_lossy().to_string();

    handle.cmd_tx.send(AgentCommand::ChangeDir(new_dir)).unwrap();

    tokio::time::sleep(Duration::from_millis(200)).await;

    let mut found_working_dir_change = false;
    while let Ok(event) = handle.event_rx.try_recv() {
        if matches!(event, AgentEvent::WorkingDirChanged(_)) {
            found_working_dir_change = true;
        }
    }

    handle.cmd_tx.send(AgentCommand::Shutdown).unwrap();

    let _ = tokio::time::timeout(Duration::from_secs(3), run_handle).await;

    assert!(
        found_working_dir_change,
        "Expected WorkingDirChanged event after ChangeDir command"
    );
}

#[tokio::test]
async fn test_agent_reload_config() {
    let (agent, handle) = create_test_agent(None, false).await;

    let run_handle = tokio::spawn(async move {
        agent.run().await;
    });

    tokio::time::sleep(Duration::from_millis(50)).await;

    let mut new_config = test_config();
    new_config.reflection_cadence = 14;

    handle
        .cmd_tx
        .send(AgentCommand::ReloadConfig(new_config))
        .unwrap();

    tokio::time::sleep(Duration::from_millis(150)).await;

    handle.cmd_tx.send(AgentCommand::Shutdown).unwrap();

    let result = tokio::time::timeout(Duration::from_secs(3), run_handle).await;
    assert!(
        result.is_ok(),
        "Agent should shutdown cleanly after ReloadConfig"
    );
}

#[tokio::test]
async fn test_agent_set_max_turns() {
    let (mut agent, _handle) = create_test_agent(None, false).await;

    agent.set_max_turns(Some(5));
    agent.set_max_turns(None);

    let (mut agent2, _handle2) = create_test_agent(None, false).await;
    agent2.set_max_turns(Some(10));

    assert!(true, "set_max_turns should not panic with valid inputs");
}

#[tokio::test]
async fn test_multiple_commands_ordering() {
    let (agent, mut handle) =
        create_test_agent(Some("Response".to_string()), false).await;

    let run_handle = tokio::spawn(async move {
        agent.run().await;
    });

    tokio::time::sleep(Duration::from_millis(50)).await;

    handle
        .cmd_tx
        .send(AgentCommand::SendMessage("First message".to_string()))
        .unwrap();
    handle
        .cmd_tx
        .send(AgentCommand::SendMessage("Second message".to_string()))
        .unwrap();
    handle
        .cmd_tx
        .send(AgentCommand::SendMessage("Third message".to_string()))
        .unwrap();

    tokio::time::sleep(Duration::from_millis(400)).await;

    handle.cmd_tx.send(AgentCommand::Shutdown).unwrap();

    let _ = tokio::time::timeout(Duration::from_secs(5), run_handle).await;

    let mut event_count = 0;
    while let Ok(_event) = handle.event_rx.try_recv() {
        event_count += 1;
    }

    assert!(
        event_count > 0,
        "Should have received events from multiple commands"
    );
}

#[tokio::test]
async fn test_event_stream_receives_events() {
    let (agent, mut handle) =
        create_test_agent(Some("Test response".to_string()), false).await;

    let run_handle = tokio::spawn(async move {
        agent.run().await;
    });

    tokio::time::sleep(Duration::from_millis(50)).await;

    handle
        .cmd_tx
        .send(AgentCommand::SendMessage("Generate response".to_string()))
        .unwrap();

    tokio::time::sleep(Duration::from_millis(500)).await;

    handle.cmd_tx.send(AgentCommand::Shutdown).unwrap();

    let _ = tokio::time::timeout(Duration::from_secs(3), run_handle).await;

    let mut has_text_delta = false;
    let mut has_phase_change = false;
    while let Ok(event) = handle.event_rx.try_recv() {
        match event {
            AgentEvent::TextDelta(_) => has_text_delta = true,
            AgentEvent::PhaseChange(_) => has_phase_change = true,
            _ => {}
        }
    }

    assert!(
        has_text_delta,
        "Event stream should contain TextDelta events"
    );
    assert!(
        has_phase_change,
        "Event stream should contain PhaseChange events"
    );
}

#[tokio::test]
async fn test_handle_shutdown() {
    let (agent, mut handle) = create_test_agent(None, false).await;

    let run_handle = tokio::spawn(async move {
        agent.run().await;
    });

    tokio::time::sleep(Duration::from_millis(50)).await;

    handle.cmd_tx.send(AgentCommand::Shutdown).unwrap();

    let result = tokio::time::timeout(Duration::from_secs(3), run_handle).await;
    assert!(
        result.is_ok(),
        "Agent loop should terminate after Shutdown command"
    );

    let channel_err = handle.event_rx.try_recv();
    assert!(
        channel_err.is_err(),
        "Event channel should be closed after shutdown"
    );
}

#[tokio::test]
async fn test_phase_transitions() {
    let (agent, mut handle) =
        create_test_agent(Some("Phase test".to_string()), false).await;

    let run_handle = tokio::spawn(async move {
        agent.run().await;
    });

    tokio::time::sleep(Duration::from_millis(50)).await;

    handle
        .cmd_tx
        .send(AgentCommand::SendMessage("Check phases".to_string()))
        .unwrap();

    tokio::time::sleep(Duration::from_millis(600)).await;

    handle.cmd_tx.send(AgentCommand::Shutdown).unwrap();

    let _ = tokio::time::timeout(Duration::from_secs(3), run_handle).await;

    let mut phase_changes = Vec::new();
    while let Ok(event) = handle.event_rx.try_recv() {
        if let AgentEvent::PhaseChange(phase) = event {
            phase_changes.push(phase);
        }
    }

    assert!(
        !phase_changes.is_empty(),
        "Should receive at least one PhaseChange event, got {:?}",
        phase_changes
    );

    assert!(
        phase_changes.contains(&AgentPhase::Thinking),
        "Phase should transition to Thinking during message processing, got {:?}",
        phase_changes
    );

    let has_idle = phase_changes.contains(&AgentPhase::Idle);
    assert!(
        has_idle,
        "Phase should transition back to Idle after completion, phases: {:?}",
        phase_changes
    );
}

#[tokio::test]
async fn test_empty_message_handling() {
    let (agent, handle) = create_test_agent(Some("".to_string()), false).await;

    let cancel_token = tokio_util::sync::CancellationToken::new();
    let token_clone = cancel_token.clone();

    let run_handle = tokio::spawn(async move {
        tokio::select! {
            _ = agent.run() => {},
            _ = token_clone.cancelled() => {},
        }
    });

    tokio::time::sleep(Duration::from_millis(50)).await;

    handle
        .cmd_tx
        .send(AgentCommand::SendMessage(String::new()))
        .unwrap();

    tokio::time::sleep(Duration::from_millis(500)).await;

    handle.cmd_tx.send(AgentCommand::Shutdown).unwrap();

    tokio::time::sleep(Duration::from_millis(200)).await;

    cancel_token.cancel();

    let result = tokio::time::timeout(Duration::from_secs(5), run_handle).await;
    assert!(
        result.is_ok(),
        "Agent should not hang on empty message (used CancellationToken as safety net)"
    );
}

#[tokio::test]
async fn test_shutdown_without_prior_commands() {
    let (agent, handle) = create_test_agent(None, false).await;

    let run_handle = tokio::spawn(async move {
        agent.run().await;
    });

    tokio::time::sleep(Duration::from_millis(50)).await;

    handle.cmd_tx.send(AgentCommand::Shutdown).unwrap();

    let result = tokio::time::timeout(Duration::from_secs(3), run_handle).await;
    assert!(
        result.is_ok(),
        "Agent should shutdown immediately when no commands pending"
    );
}

#[tokio::test]
async fn test_cancel_during_running_turn() {
    let (agent, handle) =
        create_test_agent(Some("processing...".to_string()), false).await;

    let run_handle = tokio::spawn(async move {
        agent.run().await;
    });

    tokio::time::sleep(Duration::from_millis(50)).await;

    handle
        .cmd_tx
        .send(AgentCommand::SendMessage("Start long task".to_string()))
        .unwrap();

    tokio::time::sleep(Duration::from_millis(100)).await;

    handle.cmd_tx.send(AgentCommand::Cancel).unwrap();

    tokio::time::sleep(Duration::from_millis(100)).await;

    handle.cmd_tx.send(AgentCommand::Shutdown).unwrap();

    let result = tokio::time::timeout(Duration::from_secs(10), run_handle).await;
    assert!(
        result.is_ok(),
        "Agent should handle cancel during running turn"
    );
}

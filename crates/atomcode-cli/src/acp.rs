//! Agent Client Protocol (ACP) — JSON-RPC over stdio for editors and IDEs that speak ACP.
//!
//! Run: `atomcode acp` (configure the client to launch this binary with the `acp` subcommand).

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;

use agent_client_protocol::{self as acp, Client as _};
use atomcode_core::config::Config;
use atomcode_core::conversation::Conversation;
use atomcode_core::provider;
use atomcode_core::session::{Session, SessionId, SessionManager};
use atomcode_core::tool::{
    bash::BashTool, edit::EditFileTool, glob::GlobTool, grep::GrepTool, list_dir::ListDirTool,
    read::ReadFileTool, search_replace::SearchReplaceTool, web_fetch::WebFetchTool,
    web_search::WebSearchTool, write::WriteFileTool, ToolContext, ToolRegistry,
};
use atomcode_core::turn::event::{TurnEvent, TurnResult};
use atomcode_core::turn::permission::{AutoPermissionDecider, AutoPermissionMode};
use atomcode_core::turn::runner::TurnRunner;
use async_trait::async_trait;
use tokio::sync::{oneshot, Mutex, RwLock};
use tokio_util::compat::{TokioAsyncReadCompatExt as _, TokioAsyncWriteCompatExt as _};
use tokio_util::sync::CancellationToken;

type NotifyTx = tokio::sync::mpsc::UnboundedSender<(acp::SessionNotification, oneshot::Sender<()>)>;

struct AcpSession {
    working_dir: PathBuf,
    /// Shared with [`TurnRunner`] task.
    conversation: Arc<Mutex<Conversation>>,
    /// Persisted AtomCode session (same storage as TUI/daemon).
    persist: Session,
}

pub struct AtomCodeAcpAgent {
    notify_tx: NotifyTx,
    config: Config,
    /// Map key: `SessionId` string form
    sessions: Arc<RwLock<HashMap<String, Arc<Mutex<AcpSession>>>>>,
    cancel_tokens: Arc<RwLock<HashMap<String, CancellationToken>>>,
}

impl AtomCodeAcpAgent {
    fn new(notify_tx: NotifyTx, config: Config) -> Self {
        Self {
            notify_tx,
            config,
            sessions: Arc::new(RwLock::new(HashMap::new())),
            cancel_tokens: Arc::new(RwLock::new(HashMap::new())),
        }
    }

    async fn send_update(&self, session_id: &str, update: acp::SessionUpdate) -> acp::Result<()> {
        let (tx, rx) = oneshot::channel();
        self.notify_tx
            .send((
                acp::SessionNotification::new(acp::SessionId::new(session_id.to_string()), update),
                tx,
            ))
            .map_err(|_| acp::Error::internal_error())?;
        rx.await.map_err(|_| acp::Error::internal_error())?;
        Ok(())
    }

    fn extract_user_text(prompt: &[acp::ContentBlock]) -> String {
        let mut out = String::new();
        for block in prompt {
            match block {
                acp::ContentBlock::Text(t) => {
                    if !out.is_empty() {
                        out.push('\n');
                    }
                    out.push_str(&t.text);
                }
                acp::ContentBlock::Image(_) => {
                    if !out.is_empty() {
                        out.push('\n');
                    }
                    out.push_str("[image]");
                }
                acp::ContentBlock::Audio(_) => {
                    if !out.is_empty() {
                        out.push('\n');
                    }
                    out.push_str("[audio]");
                }
                acp::ContentBlock::ResourceLink(r) => {
                    if !out.is_empty() {
                        out.push('\n');
                    }
                    out.push_str(&r.uri);
                }
                acp::ContentBlock::Resource(_) => {
                    if !out.is_empty() {
                        out.push('\n');
                    }
                    out.push_str("[resource]");
                }
                _ => {}
            }
        }
        out
    }
}

#[async_trait(?Send)]
impl acp::Agent for AtomCodeAcpAgent {
    async fn initialize(
        &self,
        _arguments: acp::InitializeRequest,
    ) -> acp::Result<acp::InitializeResponse> {
        Ok(acp::InitializeResponse::new(acp::ProtocolVersion::V1)
            .agent_capabilities(acp::AgentCapabilities::new().load_session(true))
            .agent_info(
                acp::Implementation::new("atomcode", env!("CARGO_PKG_VERSION")).title("AtomCode"),
            ))
    }

    async fn authenticate(
        &self,
        _arguments: acp::AuthenticateRequest,
    ) -> acp::Result<acp::AuthenticateResponse> {
        Ok(acp::AuthenticateResponse::default())
    }

    async fn new_session(&self, args: acp::NewSessionRequest) -> acp::Result<acp::NewSessionResponse> {
        let working_dir = std::fs::canonicalize(&args.cwd).unwrap_or(args.cwd);

        let sid = uuid::Uuid::new_v4().to_string();
        let conversation = Arc::new(Mutex::new(Conversation::new()));
        let persist = Session::new(working_dir.clone());

        let inner = Arc::new(Mutex::new(AcpSession {
            working_dir,
            conversation: conversation.clone(),
            persist,
        }));

        let mut sessions = self.sessions.write().await;
        sessions.insert(sid.clone(), inner);
        drop(sessions);

        Ok(acp::NewSessionResponse::new(acp::SessionId::new(sid)))
    }

    async fn load_session(
        &self,
        args: acp::LoadSessionRequest,
    ) -> acp::Result<acp::LoadSessionResponse> {
        let working_dir = std::fs::canonicalize(&args.cwd).unwrap_or(args.cwd);

        let atom_sid = SessionId::from_string(args.session_id.to_string());
        let sm = SessionManager::new(&working_dir);
        let persist = sm
            .load(&atom_sid)
            .unwrap_or_else(|_| Session::new(working_dir.clone()));
        let mut conv = Conversation::new();
        conv.messages = persist.messages.clone();

        let conversation = Arc::new(Mutex::new(conv));
        let inner = Arc::new(Mutex::new(AcpSession {
            working_dir,
            conversation: conversation.clone(),
            persist,
        }));

        let mut sessions = self.sessions.write().await;
        sessions.insert(args.session_id.to_string(), inner);
        Ok(acp::LoadSessionResponse::new())
    }

    async fn prompt(&self, args: acp::PromptRequest) -> acp::Result<acp::PromptResponse> {
        let sid_key = args.session_id.to_string();
        let user_text = Self::extract_user_text(&args.prompt);
        if user_text.is_empty() {
            return Ok(acp::PromptResponse::new(acp::StopReason::EndTurn));
        }

        let session_arc = {
            let sessions = self.sessions.read().await;
            sessions
                .get(&sid_key)
                .cloned()
                .ok_or_else(|| acp::Error::invalid_params())?
        };

        {
            let inner = session_arc.lock().await;
            let mut conv = inner.conversation.lock().await;
            conv.add_user_message(&user_text);
        }

        let cancel = CancellationToken::new();
        {
            let mut map = self.cancel_tokens.write().await;
            map.insert(sid_key.clone(), cancel.clone());
        }

        let config = self.config.clone();
        let provider_name = config.default_provider.clone();
        let provider_config = config
            .providers
            .get(&provider_name)
            .ok_or_else(|| acp::Error::internal_error())?
            .clone();
        let provider = provider::create_provider(&provider_config)
            .map_err(|_| acp::Error::internal_error())?;

        let working_dir = {
            let inner = session_arc.lock().await;
            inner.working_dir.clone()
        };

        let tool_context = ToolContext::new(working_dir.clone());
        let mut tool_registry = ToolRegistry::new();
        tool_registry.register(Box::new(ReadFileTool));
        tool_registry.register(Box::new(WriteFileTool));
        tool_registry.register(Box::new(EditFileTool));
        tool_registry.register(Box::new(BashTool));
        tool_registry.register(Box::new(GrepTool));
        tool_registry.register(Box::new(GlobTool));
        tool_registry.register(Box::new(ListDirTool));
        tool_registry.register(Box::new(WebSearchTool));
        tool_registry.register(Box::new(WebFetchTool));
        tool_registry.register(Box::new(SearchReplaceTool));
        let shared_tools = Arc::new(tool_registry);

        let permission = Box::new(AutoPermissionDecider::new(AutoPermissionMode::BypassAll));
        let mut turn_runner = TurnRunner {
            provider: provider.into(),
            tools: shared_tools,
            context: tool_context,
            config: config.clone(),
            permission,
            recently_edited_files: Vec::new(),
        };

        let system_prompt = build_acp_system_prompt(&working_dir);
        let (turn_tx, mut turn_rx) = tokio::sync::mpsc::unbounded_channel::<TurnEvent>();

        let conv_for_task = {
            let inner = session_arc.lock().await;
            inner.conversation.clone()
        };
        let cancel_run = cancel.clone();
        tokio::task::spawn_local(async move {
            loop {
                let mut conv = conv_for_task.lock().await;
                let result = turn_runner
                    .run(&mut conv, &system_prompt, &turn_tx, cancel_run.clone())
                    .await;
                match result {
                    TurnResult::Responded { .. } => break,
                    TurnResult::UsedTools { .. } => continue,
                    TurnResult::Failed(e) => {
                        let _ = turn_tx.send(TurnEvent::Error(e));
                        break;
                    }
                    TurnResult::Cancelled => break,
                }
            }
        });

        while let Some(ev) = turn_rx.recv().await {
            if cancel.is_cancelled() {
                break;
            }
            match ev {
                TurnEvent::TextDelta(text) => {
                    let chunk = acp::ContentChunk::new(acp::ContentBlock::Text(acp::TextContent::new(
                        text,
                    )));
                    self.send_update(&sid_key, acp::SessionUpdate::AgentMessageChunk(chunk))
                        .await?;
                }
                TurnEvent::ToolCallStarted { id, name, arguments } => {
                    let tool_id = acp::ToolCallId::new(id);
                    let title = format!("{name}");
                    let tc = acp::ToolCall::new(tool_id.clone(), title).kind(acp::ToolKind::Other);
                    self.send_update(&sid_key, acp::SessionUpdate::ToolCall(tc))
                        .await?;
                    let fields = acp::ToolCallUpdateFields::new()
                        .status(acp::ToolCallStatus::InProgress)
                        .title(name)
                        .content(vec![acp::ToolCallContent::from(arguments)]);
                    self.send_update(
                        &sid_key,
                        acp::SessionUpdate::ToolCallUpdate(acp::ToolCallUpdate::new(
                            tool_id,
                            fields,
                        )),
                    )
                    .await?;
                }
                TurnEvent::ToolCallResult {
                    call_id,
                    name: _,
                    output,
                    success,
                    duration: _,
                } => {
                    let tool_id = acp::ToolCallId::new(call_id);
                    let status = if success {
                        acp::ToolCallStatus::Completed
                    } else {
                        acp::ToolCallStatus::Failed
                    };
                    let fields = acp::ToolCallUpdateFields::new()
                        .status(status)
                        .content(vec![acp::ToolCallContent::from(output)]);
                    self.send_update(
                        &sid_key,
                        acp::SessionUpdate::ToolCallUpdate(acp::ToolCallUpdate::new(
                            tool_id,
                            fields,
                        )),
                    )
                    .await?;
                }
                TurnEvent::TokenUsage { .. } => {}
                TurnEvent::Error(e) => {
                    let chunk = acp::ContentChunk::new(acp::ContentBlock::Text(
                        acp::TextContent::new(format!("[error] {e}")),
                    ));
                    self.send_update(&sid_key, acp::SessionUpdate::AgentMessageChunk(chunk))
                        .await?;
                }
                TurnEvent::ContextStats { .. } | TurnEvent::ToolCallStreaming { .. } => {}
            }
        }

        {
            let mut map = self.cancel_tokens.write().await;
            map.remove(&sid_key);
        }

        {
            let mut inner = session_arc.lock().await;
            let msgs = {
                let conv = inner.conversation.lock().await;
                conv.messages.clone()
            };
            inner.persist.messages = msgs;
            inner.persist.touch();
            let sm = SessionManager::new(&inner.working_dir);
            if let Err(e) = sm.save(&inner.persist) {
                eprintln!("[atomcode acp] warning: failed to save session: {e}");
            }
        }

        let stop = if cancel.is_cancelled() {
            acp::StopReason::Cancelled
        } else {
            acp::StopReason::EndTurn
        };
        Ok(acp::PromptResponse::new(stop))
    }

    async fn cancel(&self, args: acp::CancelNotification) -> acp::Result<()> {
        let key = args.session_id.to_string();
        if let Some(t) = self.cancel_tokens.write().await.remove(&key) {
            t.cancel();
        }
        Ok(())
    }

    async fn set_session_mode(
        &self,
        _args: acp::SetSessionModeRequest,
    ) -> acp::Result<acp::SetSessionModeResponse> {
        Ok(acp::SetSessionModeResponse::default())
    }

    async fn set_session_config_option(
        &self,
        _args: acp::SetSessionConfigOptionRequest,
    ) -> acp::Result<acp::SetSessionConfigOptionResponse> {
        Err(acp::Error::method_not_found())
    }
}

fn build_acp_system_prompt(working_dir: &PathBuf) -> String {
    let cwd = working_dir.to_string_lossy();
    format!(
        r#"You are AtomCode, an expert coding agent connected via the Agent Client Protocol (ACP).

## WORKING DIRECTORY
{cwd}

## PRINCIPLES:
1. ACT, DON'T INSTRUCT — implement changes directly.
2. BE CONCISE.
3. Use tools when needed; prefer reading before editing.

"#
    )
}

/// Entry point: JSON-RPC over stdio (newline-delimited). Do not write non-protocol data to stdout.
pub async fn run_acp_stdio() -> anyhow::Result<()> {
    let config_path = Config::default_path();
    let config = Config::load(&config_path)?;

    let outgoing = tokio::io::stdout().compat_write();
    let incoming = tokio::io::stdin().compat();

    let local_set = tokio::task::LocalSet::new();
    local_set
        .run_until(async move {
            let (notify_tx, mut notify_rx) = tokio::sync::mpsc::unbounded_channel::<(
                acp::SessionNotification,
                oneshot::Sender<()>,
            )>();

            let agent = AtomCodeAcpAgent::new(notify_tx, config);
            let (conn, handle_io) =
                acp::AgentSideConnection::new(agent, outgoing, incoming, |fut| {
                    tokio::task::spawn_local(fut);
                });

            tokio::task::spawn_local(async move {
                while let Some((notification, done)) = notify_rx.recv().await {
                    let result = conn.session_notification(notification).await;
                    if let Err(e) = result {
                        eprintln!("[atomcode acp] session_notification error: {e}");
                        let _ = done.send(());
                        break;
                    }
                    let _ = done.send(());
                }
            });

            handle_io.await.map_err(|e| anyhow::anyhow!("{e}"))
        })
        .await
}

//! Agent Client Protocol (ACP) — JSON-RPC over stdio for editors and IDEs that speak ACP.
//!
//! Run: `atomcode acp` (configure the client to launch this binary with the `acp` subcommand).

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use agent_client_protocol::{self as acp, Client as _};
use async_trait::async_trait;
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
    /// Active `[providers.<name>]` key for this ACP session (see `~/.atomcode/config.toml`).
    provider_key: String,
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
            .map_err(|e| {
                acp::Error::into_internal_error(std::io::Error::new(
                    std::io::ErrorKind::BrokenPipe,
                    format!("ACP notify channel closed: {e}"),
                ))
            })?;
        rx.await
            .map_err(|_| acp::Error::internal_error().data("ACP notify waiter dropped"))?;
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

/// Map internal tool names to ACP [`ToolKind`] so clients can pick icons and layout (read vs terminal vs search).
fn acp_tool_kind(tool_name: &str) -> acp::ToolKind {
    match tool_name {
        "read_file" | "list_directory" => acp::ToolKind::Read,
        "write_file" | "edit_file" | "search_replace" => acp::ToolKind::Edit,
        "grep" | "glob" | "web_search" => acp::ToolKind::Search,
        "web_fetch" => acp::ToolKind::Fetch,
        "bash" => acp::ToolKind::Execute,
        _ => acp::ToolKind::Other,
    }
}

/// Best-effort file/directory paths for ACP "follow-along" (`ToolCall.locations`).
fn acp_tool_locations(tool_name: &str, arguments: &str) -> Vec<acp::ToolCallLocation> {
    let Ok(v) = serde_json::from_str::<serde_json::Value>(arguments) else {
        return Vec::new();
    };
    let path_str: Option<&str> = match tool_name {
        "read_file" | "write_file" | "edit_file" => v.get("file_path").and_then(|x| x.as_str()),
        "search_replace" => v.get("path").and_then(|x| x.as_str()),
        "grep" | "glob" | "list_directory" => v.get("path").and_then(|x| x.as_str()),
        _ => None,
    };
    path_str
        .filter(|s| !s.is_empty())
        .map(|s| vec![acp::ToolCallLocation::new(PathBuf::from(s))])
        .unwrap_or_default()
}

/// [`session/set_config_option`] id for switching the active provider (model stack).
const ACP_PROVIDER_CONFIG_ID: &str = "atomcode.provider";

/// Build ACP session config selectors from `config.toml` `[providers.*]` entries.
fn acp_provider_config_options(
    config: &atomcode_core::config::Config,
    current: &str,
) -> Vec<acp::SessionConfigOption> {
    let mut keys: Vec<String> = config.providers.keys().cloned().collect();
    keys.sort();
    if keys.is_empty() {
        return Vec::new();
    }
    let current_value = if keys.iter().any(|k| k == current) {
        current.to_string()
    } else {
        keys[0].clone()
    };
    let select_opts: Vec<acp::SessionConfigSelectOption> = keys
        .into_iter()
        .map(|k| {
            let name = config
                .providers
                .get(&k)
                .map(|p| format!("{k} — {}", p.model))
                .unwrap_or_else(|| k.clone());
            acp::SessionConfigSelectOption::new(k, name)
        })
        .collect();
    vec![acp::SessionConfigOption::select(
        ACP_PROVIDER_CONFIG_ID,
        "Provider / model",
        acp::SessionConfigValueId::new(current_value.as_str()),
        select_opts,
    )
    .description("Maps to a [providers.<name>] block in ~/.atomcode/config.toml.")]
}

#[async_trait(?Send)]
impl acp::Agent for AtomCodeAcpAgent {
    async fn initialize(
        &self,
        _arguments: acp::InitializeRequest,
    ) -> acp::Result<acp::InitializeResponse> {
        Ok(acp::InitializeResponse::new(acp::ProtocolVersion::V1)
            .agent_capabilities(
                acp::AgentCapabilities::new()
                    .load_session(true)
                    .session_capabilities(
                        acp::SessionCapabilities::new().close(acp::SessionCloseCapabilities::new()),
                    ),
            )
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

    async fn new_session(
        &self,
        args: acp::NewSessionRequest,
    ) -> acp::Result<acp::NewSessionResponse> {
        let working_dir = std::fs::canonicalize(&args.cwd).unwrap_or(args.cwd);

        if self.config.providers.is_empty() {
            return Err(acp::Error::invalid_params().data(
                "no providers in config — add a [providers.*] section to ~/.atomcode/config.toml",
            ));
        }

        let provider_key = self.config.default_provider.clone();
        if !self.config.providers.contains_key(&provider_key) {
            return Err(acp::Error::invalid_params().data(format!(
                "default_provider '{provider_key}' is missing from [providers] in config.toml"
            )));
        }

        let sid = uuid::Uuid::new_v4().to_string();
        let conversation = Arc::new(Mutex::new(Conversation::new()));
        let persist = Session::new(working_dir.clone());

        let inner = Arc::new(Mutex::new(AcpSession {
            working_dir,
            conversation: conversation.clone(),
            persist,
            provider_key: provider_key.clone(),
        }));

        let mut sessions = self.sessions.write().await;
        sessions.insert(sid.clone(), inner);
        drop(sessions);

        let opts = acp_provider_config_options(&self.config, &provider_key);
        Ok(acp::NewSessionResponse::new(acp::SessionId::new(sid)).config_options(Some(opts)))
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
                .ok_or_else(acp::Error::invalid_params)?
        };

        let (working_dir, conv_for_task, session_config) = {
            let session = session_arc.lock().await;
            {
                let mut conv = session.conversation.lock().await;
                conv.add_user_message(&user_text);
            }
            let mut cfg = self.config.clone();
            cfg.default_provider = session.provider_key.clone();
            (
                session.working_dir.clone(),
                session.conversation.clone(),
                cfg,
            )
        };

        let provider_name = session_config.default_provider.clone();
        let provider_config = session_config
            .providers
            .get(&provider_name)
            .ok_or_else(|| {
                acp::Error::new(
                    i32::from(acp::ErrorCode::InvalidParams),
                    format!("provider '{provider_name}' is not configured"),
                )
            })?
            .clone();
        let provider = provider::create_provider(&provider_config).map_err(acp::Error::from)?;

        let cancel = CancellationToken::new();
        {
            let mut map = self.cancel_tokens.write().await;
            map.insert(sid_key.clone(), cancel.clone());
        }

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
            config: session_config.clone(),
            permission,
            recently_edited_files: Vec::new(),
            recent_calls: Vec::new(),
            file_read_counts: HashMap::new(),
        };

        let system_prompt = build_acp_system_prompt(&working_dir);
        let (turn_tx, mut turn_rx) = tokio::sync::mpsc::unbounded_channel::<TurnEvent>();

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

        let loop_result: acp::Result<()> = async {
            while let Some(ev) = turn_rx.recv().await {
                if cancel.is_cancelled() {
                    break;
                }
                match ev {
                    TurnEvent::TextDelta(text) => {
                        let chunk = acp::ContentChunk::new(acp::ContentBlock::Text(
                            acp::TextContent::new(text),
                        ));
                        self.send_update(&sid_key, acp::SessionUpdate::AgentMessageChunk(chunk))
                            .await?;
                    }
                    TurnEvent::ToolCallStarted {
                        id,
                        name,
                        arguments,
                    } => {
                        let tool_id = acp::ToolCallId::new(id);
                        let kind = acp_tool_kind(&name);
                        let locations = acp_tool_locations(&name, &arguments);
                        let title = name.to_string();
                        let mut tc = acp::ToolCall::new(tool_id.clone(), title)
                            .kind(kind)
                            .locations(locations);
                        if let Ok(raw) = serde_json::from_str::<serde_json::Value>(&arguments) {
                            tc = tc.raw_input(raw);
                        }
                        self.send_update(&sid_key, acp::SessionUpdate::ToolCall(tc))
                            .await?;
                        let fields = acp::ToolCallUpdateFields::new()
                            .status(acp::ToolCallStatus::InProgress)
                            .kind(kind)
                            .title(name)
                            .content(vec![acp::ToolCallContent::from(arguments)]);
                        self.send_update(
                            &sid_key,
                            acp::SessionUpdate::ToolCallUpdate(acp::ToolCallUpdate::new(
                                tool_id, fields,
                            )),
                        )
                        .await?;
                    }
                    TurnEvent::ToolCallResult {
                        call_id,
                        name,
                        output,
                        success,
                        duration: _,
                    } => {
                        let tool_id = acp::ToolCallId::new(call_id);
                        let kind = acp_tool_kind(&name);
                        let status = if success {
                            acp::ToolCallStatus::Completed
                        } else {
                            acp::ToolCallStatus::Failed
                        };
                        let mut fields = acp::ToolCallUpdateFields::new()
                            .status(status)
                            .kind(kind)
                            .content(vec![acp::ToolCallContent::from(output.clone())]);
                        fields = fields.raw_output(serde_json::Value::String(output));
                        self.send_update(
                            &sid_key,
                            acp::SessionUpdate::ToolCallUpdate(acp::ToolCallUpdate::new(
                                tool_id, fields,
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
                    TurnEvent::ContextStats { .. }
                    | TurnEvent::ToolCallStreaming { .. }
                    | TurnEvent::WorkingDirChanged(_) => {}
                }
            }
            Ok(())
        }
        .await;

        let _ = self.cancel_tokens.write().await.remove(&sid_key);

        loop_result?;

        {
            let mut session = session_arc.lock().await;
            let msgs = {
                let conv = session.conversation.lock().await;
                conv.messages.clone()
            };
            session.persist.messages = msgs;
            session.persist.touch();
            let sm = SessionManager::new(&session.working_dir);
            if let Err(e) = sm.save(&session.persist) {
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

    async fn load_session(
        &self,
        args: acp::LoadSessionRequest,
    ) -> acp::Result<acp::LoadSessionResponse> {
        let working_dir = std::fs::canonicalize(&args.cwd).unwrap_or(args.cwd);

        let atom_sid = SessionId::from_string(args.session_id.to_string());
        let sm = SessionManager::new(&working_dir);
        let persist = sm.load(&atom_sid).map_err(|e| {
            if e.kind() == std::io::ErrorKind::NotFound {
                acp::Error::resource_not_found(Some(format!("session {atom_sid}")))
            } else {
                acp::Error::into_internal_error(e)
            }
        })?;
        let mut conv = Conversation::new();
        conv.messages = persist.messages.clone();

        let conversation = Arc::new(Mutex::new(conv));

        if self.config.providers.is_empty() {
            return Err(acp::Error::invalid_params().data(
                "no providers in config — add a [providers.*] section to ~/.atomcode/config.toml",
            ));
        }
        let provider_key = self.config.default_provider.clone();
        if !self.config.providers.contains_key(&provider_key) {
            return Err(acp::Error::invalid_params().data(format!(
                "default_provider '{provider_key}' is missing from [providers] in config.toml"
            )));
        }

        let inner = Arc::new(Mutex::new(AcpSession {
            working_dir,
            conversation: conversation.clone(),
            persist,
            provider_key: provider_key.clone(),
        }));

        let sid_key = args.session_id.to_string();
        let mut sessions = self.sessions.write().await;
        if sessions.contains_key(&sid_key) {
            return Err(
                acp::Error::invalid_params().data("session is already active in this agent process"),
            );
        }
        sessions.insert(sid_key, inner);
        let opts = acp_provider_config_options(&self.config, &provider_key);
        Ok(acp::LoadSessionResponse::new().config_options(Some(opts)))
    }

    async fn set_session_mode(
        &self,
        _args: acp::SetSessionModeRequest,
    ) -> acp::Result<acp::SetSessionModeResponse> {
        Err(acp::Error::method_not_found())
    }

    async fn set_session_config_option(
        &self,
        args: acp::SetSessionConfigOptionRequest,
    ) -> acp::Result<acp::SetSessionConfigOptionResponse> {
        if args.config_id != acp::SessionConfigId::new(ACP_PROVIDER_CONFIG_ID) {
            return Err(acp::Error::invalid_params().data(format!(
                "unknown session config option id {}, expected {}",
                args.config_id, ACP_PROVIDER_CONFIG_ID
            )));
        }

        let new_key = args.value.to_string();
        if !self.config.providers.contains_key(&new_key) {
            return Err(acp::Error::invalid_params().data(format!(
                "unknown provider '{new_key}' — valid keys are listed in ~/.atomcode/config.toml [providers.*]"
            )));
        }

        let sid_key = args.session_id.to_string();
        let session_arc = {
            let sessions = self.sessions.read().await;
            sessions
                .get(&sid_key)
                .cloned()
                .ok_or_else(|| acp::Error::invalid_params().data("unknown session"))?
        };

        let current = {
            let mut s = session_arc.lock().await;
            s.provider_key = new_key;
            s.provider_key.clone()
        };

        let opts = acp_provider_config_options(&self.config, &current);
        Ok(acp::SetSessionConfigOptionResponse::new(opts))
    }

    async fn close_session(
        &self,
        args: acp::CloseSessionRequest,
    ) -> acp::Result<acp::CloseSessionResponse> {
        let key = args.session_id.to_string();
        if let Some(t) = self.cancel_tokens.write().await.remove(&key) {
            t.cancel();
        }
        self.sessions.write().await.remove(&key);
        Ok(acp::CloseSessionResponse::new())
    }
}

fn build_acp_system_prompt(working_dir: &Path) -> String {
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
                    if let Err(e) = conn.session_notification(notification).await {
                        eprintln!("[atomcode acp] session_notification error: {e}");
                    }
                    let _ = done.send(());
                }
            });

            handle_io.await.map_err(|e| anyhow::anyhow!("{e}"))
        })
        .await
}

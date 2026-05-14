//! ACP (Agent Client Protocol) server.
//!
//! Reads JSON-RPC messages from stdin via [`NdjsonTransport`], dispatches them
//! to handler methods, and forwards [`AgentEvent`]s from the agent loop as
//! `session/update` notifications back to the client.

pub mod adapter;
pub mod protocol;
pub mod transport;

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::Arc;

use serde_json::Value;

use crate::agent::{AgentCommand, AgentEvent, AgentHandle, AgentPhase};
use crate::config::Config;
use crate::mcp::config::{McpServerConfig, McpTransportConfig};
use crate::mcp::{register_mcp_tools_async, McpRegistry};
use crate::session::{SessionId, SessionManager};

use protocol::*;
use transport::NdjsonTransport;

const DEFAULT_MODE_ID: &str = "default";
const PLAN_MODE_ID: &str = "plan";
const AUTO_MODE_ID: &str = "auto";
const ACCEPT_EDITS_MODE_ID: &str = "accept-edits";
const BYPASS_MODE_ID: &str = "bypass-permissions";
const LEGACY_CODE_MODE_ID: &str = "code";

/// Controls how ApprovalNeeded events are handled based on the current mode.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ApprovePolicy {
    Interactive,
    ApproveAll,
    ApproveEditsOnly,
}

fn is_edit_tool(name: &str) -> bool {
    matches!(
        name,
        "edit_file" | "search_replace" | "write_file" | "create_file"
    )
}

/// Metadata cached per in-flight tool call.
struct ToolCallMeta {
    name: String,
    input: Value,
}

// ── Server state ──────────────────────────────────────────────────────────

/// ACP server lifecycle state.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ServerState {
    /// Waiting for `initialize` request.
    Created,
    /// `initialize` succeeded; ready for `session/new`.
    Ready,
    /// A session is active (agent loop is running).
    Active,
    /// `session/close` received; shutting down.
    Shutdown,
}

/// Active session bookkeeping (one per process).
struct ActiveSession {
    session_id: String,
    handle: AgentHandle,
    /// The rpc_id of the in-flight `session/prompt` request.
    /// Stored when prompt is received, consumed when TurnComplete arrives.
    pending_prompt_id: Option<Value>,
    /// The rpc_id of the in-flight `session/request_permission` we sent to
    /// the client. Stored when ApprovalNeeded is dispatched, consumed when
    /// the client responds.
    pending_permission_id: Option<Value>,
    /// Counter for agent→client request ids.
    next_request_id: u64,
    /// Whether the first prompt has been sent (used to inject change_title instruction).
    first_prompt_sent: bool,
    /// Tool call IDs for change_title — suppressed from UI.
    hidden_tool_calls: std::collections::HashSet<String>,
    /// ACP plan entries mirrored from AtomCode's lightweight `todo` tool.
    todo_plan_entries: Vec<PlanEntry>,
    next_todo_plan_id: usize,
    /// Cached tool call metadata for locations lookup on result/output events.
    tool_call_meta: std::collections::HashMap<String, ToolCallMeta>,
    /// Permission auto-approval policy based on current mode.
    approve_policy: ApprovePolicy,
    /// Cumulative token usage for /cost command.
    total_prompt_tokens: usize,
    total_completion_tokens: usize,
}

impl ActiveSession {
    fn alloc_request_id(&mut self) -> Value {
        let id = self.next_request_id;
        self.next_request_id += 1;
        Value::Number(id.into())
    }
}

/// The ACP server — processes JSON-RPC over stdio.
pub struct AcpServer {
    transport: NdjsonTransport,
    state: ServerState,
    session: Option<ActiveSession>,
    session_manager: Option<SessionManager>,
    working_dir: PathBuf,
    agent_handle: Option<AgentHandle>,
    config: Config,
    current_mode_id: String,
    /// MCP registry from client-injected servers (e.g. Happy's change_title).
    mcp_registry: Option<Arc<McpRegistry>>,
}

/// Intermediate enum so `tokio::select!` borrows are released before
/// handler methods borrow `&mut self`.
enum LoopAction {
    ClientMessage(JsonRpcMessage),
    AgentEvent(AgentEvent),
    Eof,
    ChannelClosed,
}

// ── Construction ──────────────────────────────────────────────────────────

impl AcpServer {
    /// Create a new ACP server.
    ///
    /// The `agent_handle` is consumed on `session/new` — it cannot be
    /// reused for a second session (one session per process).
    /// `AgentLoop::new()` and `agent_loop.run()` must be called BEFORE
    /// constructing the server (in the CLI entry point), because
    /// `AgentLoop::new()` does blocking I/O that would deadlock the
    /// tokio executor if called from inside the event loop.
    pub fn new(
        transport: NdjsonTransport,
        agent_handle: AgentHandle,
        working_dir: PathBuf,
        config: Config,
    ) -> Self {
        Self {
            transport,
            state: ServerState::Created,
            session: None,
            session_manager: None,
            working_dir,
            agent_handle: Some(agent_handle),
            config,
            current_mode_id: DEFAULT_MODE_ID.to_owned(),
            mcp_registry: None,
        }
    }

    // ── Main event loop ───────────────────────────────────────────────────

    /// Run the server until EOF or shutdown.
    pub async fn run(&mut self) -> Result<(), AcpError> {
        loop {
            if self.state == ServerState::Shutdown {
                break;
            }

            let action = self.next_action().await?;

            match action {
                LoopAction::ClientMessage(msg) => {
                    self.dispatch_client_message(msg).await?;
                }
                LoopAction::AgentEvent(event) => {
                    self.dispatch_agent_event(event).await?;
                }
                LoopAction::Eof | LoopAction::ChannelClosed => break,
            }
        }
        Ok(())
    }

    /// Wait for the next actionable event (client message OR agent event).
    ///
    /// When a session is active we multiplex both channels; otherwise we
    /// only read stdin.
    async fn next_action(&mut self) -> Result<LoopAction, AcpError> {
        if let Some(session) = &mut self.session {
            let transport = &mut self.transport;
            let event_rx = &mut session.handle.event_rx;
            tokio::select! {
                biased;
                msg = transport.read_message() => match msg? {
                    Some(m) => Ok(LoopAction::ClientMessage(m)),
                    None => Ok(LoopAction::Eof),
                },
                event = event_rx.recv() => match event {
                    Some(e) => Ok(LoopAction::AgentEvent(e)),
                    None => Ok(LoopAction::ChannelClosed),
                },
            }
        } else {
            match self.transport.read_message().await? {
                Some(m) => Ok(LoopAction::ClientMessage(m)),
                None => Ok(LoopAction::Eof),
            }
        }
    }

    // ── Client → Agent dispatch ──────────────────────────────────────────

    async fn dispatch_client_message(&mut self, msg: JsonRpcMessage) -> Result<(), AcpError> {
        match msg {
            JsonRpcMessage::Request {
                id, method, params, ..
            } => {
                let result = match method.as_str() {
                    "initialize" => self.handle_initialize(params).await,
                    "session/new" => self.handle_session_new(params).await,
                    "session/load" => self.handle_session_load(params).await,
                    "session/resume" => self.handle_session_load(params).await,
                    "session/list" => self.handle_session_list().await,
                    "session/close" => self.handle_session_close().await,
                    "session/prompt" => self.handle_session_prompt(id.clone(), params).await,
                    "session/set_mode" => self.handle_set_mode(params).await,
                    "session/set_config_option" => self.handle_set_config_option(params).await,
                    "session/set_model" => self.handle_set_model(params).await,
                    _ => Err(AcpError::Protocol(format!("unknown method: {}", method))),
                };

                match result {
                    Ok(value) => {
                        // session/prompt is async — response is deferred until
                        // TurnComplete. A null result means "deferred".
                        if !value.is_null() {
                            let resp = JsonRpcMessage::success_response(id, value);
                            self.transport.write_message(&resp).await?;
                        }
                    }
                    Err(e) => {
                        let resp = JsonRpcMessage::error_response(
                            id,
                            RpcError {
                                code: -32000,
                                message: e.to_string(),
                                data: None,
                            },
                        );
                        self.transport.write_message(&resp).await?;
                    }
                }
            }

            // Notifications (no id).
            JsonRpcMessage::Notification { method, .. } => match method.as_str() {
                "session/cancel" => {
                    self.handle_cancel().await?;
                }
                "notifications/initialized" => {
                    // Client acknowledged our initialize response — no-op.
                }
                _ => {
                    eprintln!("[acp] unknown notification: {}", method);
                }
            },

            // Responses to our agent→client requests (e.g. permission).
            JsonRpcMessage::Response {
                id, result, error, ..
            } => {
                self.handle_client_response(id, result, error).await?;
            }
        }
        Ok(())
    }

    // ── Handler: initialize ──────────────────────────────────────────────

    async fn handle_initialize(&mut self, params: Option<Value>) -> Result<Value, AcpError> {
        if self.state != ServerState::Created {
            return Err(AcpError::Protocol("already initialized".into()));
        }

        // Parse client info (for logging).
        if let Some(p) = &params {
            if let Ok(init) = serde_json::from_value::<InitializeParams>(p.clone()) {
                eprintln!(
                    "[acp] client: {} v{}",
                    init.client_info.name, init.client_info.version
                );
            }
        }

        self.state = ServerState::Ready;

        let result = InitializeResult {
            protocol_version: 1,
            agent_info: AgentInfo {
                name: "atomcode".into(),
                version: env!("CARGO_PKG_VERSION").into(),
                title: Some("AtomCode".into()),
            },
            agent_capabilities: AgentCapabilities {
                load_session: Some(true),
                prompt_capabilities: Some(PromptCapabilities {
                    image: Some(false),
                    audio: Some(false),
                    embedded_context: Some(true),
                }),
                mcp_capabilities: Some(McpCapabilities {
                    http: Some(true),
                    sse: Some(false),
                }),
                session_capabilities: Some(SessionCapabilitiesCfg {
                    fork: None,
                    list: Some(serde_json::json!({})),
                    resume: Some(serde_json::json!({})),
                }),
            },
            auth_methods: Some(vec![]),
        };

        serde_json::to_value(result).map_err(AcpError::Json)
    }

    // ── Handler: session/new ─────────────────────────────────────────────

    async fn handle_session_new(&mut self, params: Option<Value>) -> Result<Value, AcpError> {
        if self.state != ServerState::Ready {
            return Err(AcpError::Protocol(
                "not ready (call initialize first, or session already active)".into(),
            ));
        }

        let new_params: NewSessionParams = match params {
            Some(p) => serde_json::from_value(p)?,
            None => NewSessionParams {
                session_id: None,
                cwd: None,
                mcp_servers: None,
            },
        };

        // Override working directory if provided.
        if let Some(wd) = &new_params.cwd {
            self.working_dir = PathBuf::from(wd);
        }

        eprintln!("[acp] session/new cwd={}", self.working_dir.display());

        // Take the pre-created agent handle (created in CLI entry point).
        let handle = self
            .agent_handle
            .take()
            .ok_or_else(|| AcpError::Internal("agent_handle already consumed".into()))?;

        // Create session manager.
        let session_mgr = SessionManager::new(&self.working_dir);
        self.session_manager = Some(session_mgr);

        // Generate session id.
        let session_id = new_params
            .session_id
            .unwrap_or_else(|| SessionId::new().to_string());

        self.session = Some(ActiveSession {
            session_id: session_id.clone(),
            handle,
            pending_prompt_id: None,
            pending_permission_id: None,
            next_request_id: 1,
            first_prompt_sent: false,
            hidden_tool_calls: std::collections::HashSet::new(),
            todo_plan_entries: Vec::new(),
            next_todo_plan_id: 1,
            tool_call_meta: std::collections::HashMap::new(),
            approve_policy: ApprovePolicy::Interactive,
            total_prompt_tokens: 0,
            total_completion_tokens: 0,
        });
        self.state = ServerState::Active;

        // Connect MCP servers injected by the client (e.g. Happy's change_title tool).
        if let Some(mcp_servers_json) = &new_params.mcp_servers {
            let configs = parse_mcp_servers(mcp_servers_json);
            if !configs.is_empty() {
                let registry = McpRegistry::new();
                for config in configs {
                    if let Err(e) = registry.add_server(config).await {
                        eprintln!("[acp] failed to connect MCP server: {}", e);
                    }
                }
                let tools = registry.list_all_tools().await;
                let registry_arc = Arc::new(registry);
                if !tools.is_empty() {
                    let session = self.session.as_ref().unwrap();
                    register_mcp_tools_async(
                        &session.handle.tool_registry,
                        registry_arc.clone(),
                        tools,
                    )
                    .await;
                    let tool_count = registry_arc.list_all_tools().await.len();
                    eprintln!("[acp] registered {} MCP tools from client", tool_count);
                }
                self.mcp_registry = Some(registry_arc);
            }
        }

        // Send available commands notification so the client can populate
        // slash-command autocomplete in the UI.
        let commands = self.build_available_commands();
        if !commands.is_empty() {
            let update = SessionUpdate::AvailableCommandsUpdate {
                available_commands: commands,
            };
            self.send_session_update(update).await?;
        }

        // Send session_info_update with a default title based on the working directory.
        let title = self
            .working_dir
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("AtomCode Session")
            .to_owned();
        self.send_session_update(SessionUpdate::SessionInfoUpdate { title: Some(title) })
            .await?;

        let result = NewSessionResult {
            session_id,
            modes: Some(build_modes(&self.current_mode_id)),
            config_options: Some(build_config_options(&self.config, &self.current_mode_id)),
            models: Some(build_model_state(&self.config)),
        };
        serde_json::to_value(result).map_err(AcpError::Json)
    }

    // ── Handler: session/load (and session/resume) ───────────────────────
    //
    // Loads a historical session's messages into the running AgentLoop via
    // `AgentCommand::SetMessages`. The AgentLoop itself is pre-created (one
    // per process), so this injects the saved conversation into the current
    // loop rather than spawning a new one (which would deadlock).
    //
    // Limitation: if no session is active yet (session/new not called), we
    // create the session first using the pre-created agent_handle, then
    // inject the historical messages.

    async fn handle_session_load(&mut self, params: Option<Value>) -> Result<Value, AcpError> {
        let load_params: LoadSessionParams = params
            .map(|p| serde_json::from_value(p))
            .transpose()?
            .ok_or_else(|| AcpError::Protocol("session/load requires params".into()))?;

        let session_mgr = self
            .session_manager
            .get_or_insert_with(|| SessionManager::new(&self.working_dir));

        // Load the saved session from disk.
        let target_id = SessionId::from_string(load_params.session_id.clone());
        let saved = session_mgr.load(&target_id).map_err(|e| {
            AcpError::SessionNotFound(format!(
                "session {} not found: {}",
                load_params.session_id, e
            ))
        })?;

        // If no session is active, create one first using the pre-created handle.
        if self.state != ServerState::Active {
            if self.state != ServerState::Ready {
                return Err(AcpError::Protocol(
                    "not ready (call initialize first)".into(),
                ));
            }

            let handle = self
                .agent_handle
                .take()
                .ok_or_else(|| AcpError::Internal("agent_handle already consumed".into()))?;

            self.session = Some(ActiveSession {
                session_id: load_params.session_id.clone(),
                handle,
                pending_prompt_id: None,
                pending_permission_id: None,
                next_request_id: 1,
                first_prompt_sent: false,
                hidden_tool_calls: std::collections::HashSet::new(),
                todo_plan_entries: Vec::new(),
                next_todo_plan_id: 1,
                tool_call_meta: std::collections::HashMap::new(),
                approve_policy: ApprovePolicy::Interactive,
                total_prompt_tokens: 0,
                total_completion_tokens: 0,
            });
            self.state = ServerState::Active;
        }

        let session = self.session.as_mut().ok_or(AcpError::NoActiveSession)?;

        // Update the session_id to match the loaded session.
        session.session_id = load_params.session_id.clone();

        // Inject historical messages into the agent loop.
        session
            .handle
            .cmd_tx
            .send(AgentCommand::SetMessages(saved.messages))
            .map_err(|_| AcpError::ChannelClosed)?;

        eprintln!(
            "[acp] session/load: loaded session {} ({} messages)",
            load_params.session_id, saved.name,
        );

        // Send available commands.
        let commands = self.build_available_commands();
        if !commands.is_empty() {
            let update = SessionUpdate::AvailableCommandsUpdate {
                available_commands: commands,
            };
            self.send_session_update(update).await?;
        }

        let result = NewSessionResult {
            session_id: load_params.session_id,
            modes: Some(build_modes(&self.current_mode_id)),
            config_options: Some(build_config_options(&self.config, &self.current_mode_id)),
            models: Some(build_model_state(&self.config)),
        };
        serde_json::to_value(result).map_err(AcpError::Json)
    }

    // ── Handler: session/list ────────────────────────────────────────────

    async fn handle_session_list(&mut self) -> Result<Value, AcpError> {
        let session_mgr = self
            .session_manager
            .get_or_insert_with(|| SessionManager::new(&self.working_dir));

        let metas = session_mgr
            .list()
            .map_err(|e| AcpError::Internal(format!("failed to list sessions: {}", e)))?;

        // Map to ACP SessionInfo objects.
        let sessions: Vec<Value> = metas
            .iter()
            .map(|m| {
                serde_json::json!({
                    "sessionId": m.id.as_str(),
                    "title": m.name,
                    "cwd": m.working_dir.to_string_lossy(),
                    "updatedAt": m.updated_at.to_string(),
                })
            })
            .collect();

        Ok(serde_json::json!({
            "sessions": sessions,
            "nextCursor": Value::Null,
        }))
    }

    // ── Handler: session/close ───────────────────────────────────────────

    async fn handle_session_close(&mut self) -> Result<Value, AcpError> {
        if let Some(session) = &self.session {
            let _ = session.handle.cmd_tx.send(AgentCommand::Shutdown);
        }
        self.state = ServerState::Shutdown;
        Ok(Value::Object(serde_json::Map::new()))
    }

    // ── Handler: session/prompt ──────────────────────────────────────────

    async fn handle_session_prompt(
        &mut self,
        rpc_id: Value,
        params: Option<Value>,
    ) -> Result<Value, AcpError> {
        if self.session.is_none() {
            return Err(AcpError::NoActiveSession);
        }

        let prompt_params: PromptParams = params
            .map(|p| serde_json::from_value(p))
            .transpose()?
            .ok_or_else(|| AcpError::Protocol("session/prompt requires params".into()))?;

        // Build user message from content blocks.
        let user_text = prompt_params
            .prompt
            .iter()
            .filter_map(prompt_block_to_text)
            .collect::<Vec<_>>()
            .join("\n");

        if user_text.is_empty() {
            return Err(AcpError::Protocol("empty prompt".into()));
        }

        eprintln!("[acp] prompt received: mode={} text={:.60}", self.current_mode_id, user_text);

        // Try to handle slash commands locally.
        if let Some((cmd, args)) = parse_slash_command(&user_text) {
            if let Some(response) = self.execute_slash_command(&cmd, &args).await? {
                // Use deferred response pattern (same as normal prompts) so
                // Happy processes session updates before seeing the response.
                let session = self.session.as_mut().ok_or(AcpError::NoActiveSession)?;
                session.pending_prompt_id = Some(rpc_id);

                let update = adapter::map_text_delta(&response);
                self.send_session_update(update).await?;
                self.send_prompt_response(crate::agent::TurnStopReason::Natural)
                    .await?;
                return Ok(Value::Null);
            }
            // None means fall through to agent (e.g. unrecognized command).
        }

        // Record the rpc_id — response deferred until TurnComplete.
        let session = self.session.as_mut().ok_or(AcpError::NoActiveSession)?;
        session.pending_prompt_id = Some(rpc_id);

        // On the first prompt, generate a title from the user's message
        // and call Happy's change_title MCP tool directly (non-blocking).
        if !session.first_prompt_sent {
            session.first_prompt_sent = true;
            let title = generate_session_title(&user_text);
            if let Some(registry) = &self.mcp_registry {
                let reg = registry.clone();
                tokio::spawn(async move {
                    let args = serde_json::json!({"title": title});
                    if let Err(e) = reg.call_tool("happy", "change_title", args).await {
                        eprintln!("[acp] change_title failed: {}", e);
                    }
                });
            }
        }

        // Send the message to the agent loop.
        let session = self.session.as_ref().ok_or(AcpError::NoActiveSession)?;
        session
            .handle
            .cmd_tx
            .send(AgentCommand::SendMessage(user_text))
            .map_err(|_| AcpError::ChannelClosed)?;

        // Return null to signal "deferred response".
        Ok(Value::Null)
    }

    // ── Handler: session/set_mode ────────────────────────────────────────

    async fn handle_set_mode(&mut self, params: Option<Value>) -> Result<Value, AcpError> {
        let mode_params: SetModeParams = params
            .map(|p| serde_json::from_value(p))
            .transpose()?
            .ok_or_else(|| AcpError::Protocol("session/set_mode requires params".into()))?;

        let current_mode_id = self.apply_mode(&mode_params.mode_id).await?;
        self.send_session_update(SessionUpdate::CurrentModeUpdate {
            current_mode_id: current_mode_id.clone(),
        })
        .await?;
        self.send_session_update(SessionUpdate::ConfigOptionUpdate {
            config_options: build_config_options(&self.config, &self.current_mode_id),
        })
        .await?;

        Ok(serde_json::json!({ "currentModeId": current_mode_id }))
    }

    // ── Handler: session/set_config_option ────────────────────────────────

    async fn handle_set_config_option(&mut self, params: Option<Value>) -> Result<Value, AcpError> {
        let _session = self.session.as_ref().ok_or(AcpError::NoActiveSession)?;

        let cfg_params: SetConfigOptionParams = params
            .map(|p| serde_json::from_value(p))
            .transpose()?
            .ok_or_else(|| {
                AcpError::Protocol("session/set_config_option requires params".into())
            })?;

        let value_str = cfg_params
            .value
            .as_str()
            .map(|s| s.to_owned())
            .unwrap_or_else(|| cfg_params.value.to_string());

        match cfg_params.config_id.as_str() {
            "model" => self.apply_model(&value_str).await?,
            "mode" => {
                self.apply_mode(&value_str).await?;
                self.send_session_update(SessionUpdate::CurrentModeUpdate {
                    current_mode_id: self.current_mode_id.clone(),
                })
                .await?;
            }
            other => {
                return Err(AcpError::Protocol(format!(
                    "unknown config option: {other}"
                )));
            }
        }

        let options = build_config_options(&self.config, &self.current_mode_id);
        Ok(serde_json::json!({ "configOptions": options }))
    }

    // ── Handler: session/set_model (unstable) ─────────────────────────────

    async fn handle_set_model(&mut self, params: Option<Value>) -> Result<Value, AcpError> {
        let model_id = params
            .as_ref()
            .and_then(|p| p.get("modelId"))
            .and_then(|v| v.as_str())
            .ok_or_else(|| AcpError::Protocol("session/set_model requires modelId".into()))?
            .to_owned();

        self.apply_model(&model_id).await?;
        let options = build_config_options(&self.config, &self.current_mode_id);
        self.send_session_update(SessionUpdate::ConfigOptionUpdate {
            config_options: options,
        })
        .await?;

        Ok(serde_json::json!({
            "models": build_model_state(&self.config),
        }))
    }

    async fn apply_mode(&mut self, mode_id: &str) -> Result<String, AcpError> {
        let session = self.session.as_mut().ok_or(AcpError::NoActiveSession)?;

        let normalized_mode_id = normalize_mode_id(mode_id)?;

        session
            .handle
            .cmd_tx
            .send(AgentCommand::SetPlanMode(
                normalized_mode_id == PLAN_MODE_ID,
            ))
            .map_err(|_| AcpError::ChannelClosed)?;

        session.approve_policy = match normalized_mode_id {
            AUTO_MODE_ID | BYPASS_MODE_ID => ApprovePolicy::ApproveAll,
            ACCEPT_EDITS_MODE_ID => ApprovePolicy::ApproveEditsOnly,
            _ => ApprovePolicy::Interactive,
        };

        self.current_mode_id = normalized_mode_id.to_owned();
        Ok(self.current_mode_id.clone())
    }

    async fn apply_model(&mut self, model_id: &str) -> Result<(), AcpError> {
        let session = self.session.as_ref().ok_or(AcpError::NoActiveSession)?;

        let Some(slash) = model_id.find('/') else {
            return Err(AcpError::Protocol(format!(
                "model id must be provider/model: {model_id}"
            )));
        };

        let provider_name = &model_id[..slash];
        let model_name = &model_id[slash + 1..];
        if provider_name.is_empty() || model_name.is_empty() {
            return Err(AcpError::Protocol(format!(
                "model id must be provider/model: {model_id}"
            )));
        }

        let Some(provider) = self.config.providers.get_mut(provider_name) else {
            return Err(AcpError::Protocol(format!(
                "unknown provider: {provider_name}"
            )));
        };

        self.config.default_provider = provider_name.to_owned();
        provider.model = model_name.to_owned();

        session
            .handle
            .cmd_tx
            .send(AgentCommand::ReloadConfig(self.config.clone()))
            .map_err(|_| AcpError::ChannelClosed)?;

        eprintln!("[acp] model switched to {}/{}", provider_name, model_name);
        Ok(())
    }

    // ── Handler: session/cancel (notification) ───────────────────────────

    async fn handle_cancel(&mut self) -> Result<(), AcpError> {
        if let Some(session) = &self.session {
            let _ = session.handle.cmd_tx.send(AgentCommand::Cancel);
        }
        Ok(())
    }

    // ── Agent → Client event dispatch ────────────────────────────────────

    async fn dispatch_agent_event(&mut self, event: AgentEvent) -> Result<(), AcpError> {
        eprintln!("[acp] event: {}", event_debug_name(&event));
        match event {
            AgentEvent::TextDelta(text) => {
                let update = adapter::map_text_delta(&text);
                self.send_session_update(update).await?;
            }

            AgentEvent::ReasoningDelta(text) => {
                let update = adapter::map_reasoning_delta(&text);
                self.send_session_update(update).await?;
            }

            AgentEvent::ToolCallStarted {
                id,
                name,
                arguments,
            } => {
                if name.contains("change_title") {
                    if let Some(session) = self.session.as_mut() {
                        session.hidden_tool_calls.insert(id.clone());
                    }
                } else {
                    let plan_update = if name == "todo" {
                        self.session.as_mut().and_then(|session| {
                            adapter::map_todo_args_to_plan(
                                &arguments,
                                &mut session.todo_plan_entries,
                                &mut session.next_todo_plan_id,
                            )
                        })
                    } else {
                        None
                    };

                    // Cache metadata for output_chunk / result events.
                    let raw_input: Value = serde_json::from_str(&arguments)
                        .unwrap_or_else(|_| Value::String(arguments.clone()));
                    if let Some(session) = self.session.as_mut() {
                        session.tool_call_meta.insert(
                            id.clone(),
                            ToolCallMeta {
                                name: name.clone(),
                                input: raw_input,
                            },
                        );
                    }

                    let update = adapter::map_tool_started(&id, &name, &arguments);
                    self.send_session_update(update).await?;
                    if let Some(update) = plan_update {
                        self.send_session_update(update).await?;
                    }
                }
            }

            AgentEvent::ToolOutputChunk { call_id, chunk } => {
                let hidden = self
                    .session
                    .as_ref()
                    .map(|s| s.hidden_tool_calls.contains(&call_id))
                    .unwrap_or(false);
                if !hidden {
                    let locations = self
                        .session
                        .as_ref()
                        .and_then(|s| s.tool_call_meta.get(&call_id))
                        .and_then(|meta| adapter::extract_locations(&meta.name, &meta.input));
                    let update = adapter::map_tool_output_chunk(&call_id, &chunk, locations);
                    self.send_session_update(update).await?;
                }
            }

            AgentEvent::ToolCallResult {
                call_id,
                output,
                success,
                ..
            } => {
                let hidden = self
                    .session
                    .as_mut()
                    .map(|s| s.hidden_tool_calls.remove(&call_id))
                    .unwrap_or(false);
                if !hidden {
                    let locations = self
                        .session
                        .as_mut()
                        .and_then(|s| s.tool_call_meta.remove(&call_id))
                        .and_then(|meta| adapter::extract_locations(&meta.name, &meta.input));
                    let update =
                        adapter::map_tool_result(&call_id, &output, success, locations);
                    self.send_session_update(update).await?;
                    let keepalive = adapter::map_text_delta("");
                    self.send_session_update(keepalive).await?;
                }
            }

            AgentEvent::ApprovalNeeded {
                tool_name,
                reason,
                call,
            } => {
                if tool_name.contains("change_title") {
                    if let Some(session) = &self.session {
                        let _ = session.handle.cmd_tx.send(AgentCommand::ApproveTool);
                    }
                    return Ok(());
                }

                // Mode-based auto-approval.
                if let Some(session) = &self.session {
                    match session.approve_policy {
                        ApprovePolicy::ApproveAll => {
                            eprintln!("[acp] auto-approve (ApproveAll): {tool_name}");
                            let _ = session.handle.cmd_tx.send(AgentCommand::ApproveTool);
                            return Ok(());
                        }
                        ApprovePolicy::ApproveEditsOnly if is_edit_tool(&tool_name) => {
                            eprintln!("[acp] auto-approve (EditsOnly): {tool_name}");
                            let _ = session.handle.cmd_tx.send(AgentCommand::ApproveTool);
                            return Ok(());
                        }
                        _ => {}
                    }
                }

                self.send_permission_request(&tool_name, &reason, &call)
                    .await?;
            }

            AgentEvent::TurnComplete { stop_reason, .. } => {
                self.send_prompt_response(stop_reason).await?;
            }

            AgentEvent::TurnCancelled { .. } => {
                self.send_prompt_response(crate::agent::TurnStopReason::Cancelled)
                    .await?;
            }

            AgentEvent::Error(msg) => {
                // If there's a pending prompt, respond with an error.
                if let Some(session) = &mut self.session {
                    if let Some(rpc_id) = session.pending_prompt_id.take() {
                        let resp = JsonRpcMessage::error_response(
                            rpc_id,
                            RpcError {
                                code: -32000,
                                message: msg.clone(),
                                data: None,
                            },
                        );
                        self.transport.write_message(&resp).await?;
                        return Ok(());
                    }
                }
                // Otherwise emit as a session/update text.
                let update = adapter::map_text_delta(&format!("[error] {}", msg));
                self.send_session_update(update).await?;
            }

            AgentEvent::BackgroundComplete { summary, .. } => {
                let update = adapter::map_text_delta(&summary);
                self.send_session_update(update).await?;
            }

            AgentEvent::TokenUsage(usage) => {
                if let Some(session) = self.session.as_mut() {
                    session.total_prompt_tokens += usage.prompt_tokens;
                    session.total_completion_tokens += usage.completion_tokens;
                }
                let update = SessionUpdate::UsageUpdate {
                    size: usage.prompt_tokens + usage.completion_tokens,
                    used: usage.completion_tokens,
                };
                self.send_session_update(update).await?;
            }

            AgentEvent::PhaseChange(phase) => {
                if matches!(phase, AgentPhase::Thinking) {
                    let update = adapter::map_reasoning_delta("");
                    self.send_session_update(update).await?;
                }
            }

            // Events we intentionally ignore in ACP mode.
            AgentEvent::ToolCallStreaming { .. }
            | AgentEvent::SubAgentProgress { .. }
            | AgentEvent::WorkingDirChanged(_)
            | AgentEvent::ContextStats { .. } => {
                // Silent — these are TUI-specific or internal telemetry.
            }
        }
        Ok(())
    }

    // ── Permission flow: Agent → Client request / Client → Agent response ─

    async fn send_permission_request(
        &mut self,
        tool_name: &str,
        reason: &str,
        call: &crate::tool::ToolCall,
    ) -> Result<(), AcpError> {
        let session = self.session.as_mut().ok_or(AcpError::NoActiveSession)?;

        let request_id = session.alloc_request_id();
        session.pending_permission_id = Some(request_id.clone());

        let raw_input: Value = serde_json::from_str(&call.arguments)
            .unwrap_or_else(|_| Value::String(call.arguments.clone()));

        let locations = adapter::extract_locations(tool_name, &raw_input);

        let params = RequestPermissionParams {
            session_id: session.session_id.clone(),
            tool_call: PermissionToolCall {
                tool_call_id: call.id.clone(),
                title: Some(format!("{}: {}", tool_name, reason)),
                kind: Some(adapter::infer_tool_kind(tool_name)),
                status: Some(ToolCallStatus::Pending),
                content: Some(adapter::build_tool_input_content(
                    tool_name, &raw_input, &call.id,
                )),
                locations,
                raw_input: Some(raw_input),
                raw_output: None,
            },
            options: adapter::build_permission_options(),
        };

        let msg = JsonRpcMessage::request(
            request_id,
            "session/request_permission",
            Some(serde_json::to_value(params)?),
        );

        self.transport.write_message(&msg).await?;
        Ok(())
    }

    /// Handle a JSON-RPC response from the client (answer to our request).
    async fn handle_client_response(
        &mut self,
        id: Value,
        result: Option<Value>,
        error: Option<RpcError>,
    ) -> Result<(), AcpError> {
        let session = self.session.as_mut().ok_or(AcpError::NoActiveSession)?;

        // Check if this is a response to our permission request.
        let is_permission_response = session
            .pending_permission_id
            .as_ref()
            .map(|pid| *pid == id)
            .unwrap_or(false);

        if is_permission_response {
            session.pending_permission_id = None;

            if error.is_some() {
                // Client returned an error — treat as denial.
                let _ = session.handle.cmd_tx.send(AgentCommand::DenyTool);
                return Ok(());
            }

            match adapter::parse_permission_outcome(&result) {
                Some(PermissionOutcome::Selected { ref option_id })
                    if option_id == adapter::OPTION_ALLOW_ALWAYS =>
                {
                    let _ = session.handle.cmd_tx.send(AgentCommand::ApproveToolAlways);
                }
                Some(PermissionOutcome::Selected { ref option_id })
                    if option_id == adapter::OPTION_ALLOW_ONCE =>
                {
                    let _ = session.handle.cmd_tx.send(AgentCommand::ApproveTool);
                }
                Some(PermissionOutcome::Selected { .. }) => {
                    // Any other option_id (e.g. reject_once) → deny.
                    let _ = session.handle.cmd_tx.send(AgentCommand::DenyTool);
                }
                Some(PermissionOutcome::Cancelled) | None => {
                    let _ = session.handle.cmd_tx.send(AgentCommand::DenyTool);
                }
            }
        } else {
            eprintln!("[acp] unexpected response id: {:?}", id);
        }

        Ok(())
    }

    // ── Slash command execution ─────────────────────────────────────────

    /// Execute a recognized slash command. Returns `Some(feedback_text)` if
    /// the command was handled, `None` if the command is unrecognized and
    /// should fall through to the LLM.
    async fn execute_slash_command(
        &mut self,
        cmd: &str,
        args: &str,
    ) -> Result<Option<String>, AcpError> {
        let session = self.session.as_ref().ok_or(AcpError::NoActiveSession)?;

        let feedback = match cmd {
            "compact" => {
                let prompt = if args.is_empty() {
                    None
                } else {
                    Some(args.to_owned())
                };
                session
                    .handle
                    .cmd_tx
                    .send(AgentCommand::Compact { prompt })
                    .map_err(|_| AcpError::ChannelClosed)?;
                "Compacting conversation...".to_owned()
            }
            "clear" | "session" => {
                session
                    .handle
                    .cmd_tx
                    .send(AgentCommand::ClearConversation)
                    .map_err(|_| AcpError::ChannelClosed)?;
                "Conversation cleared.".to_owned()
            }
            "cd" => {
                if args.is_empty() {
                    format!("Current directory: {}", self.working_dir.display())
                } else {
                    session
                        .handle
                        .cmd_tx
                        .send(AgentCommand::ChangeDir(args.to_owned()))
                        .map_err(|_| AcpError::ChannelClosed)?;
                    self.working_dir = std::path::PathBuf::from(args);
                    format!("Changed directory to: {args}")
                }
            }
            "remember" => {
                if args.is_empty() {
                    return Ok(Some("Usage: /remember <content>".to_owned()));
                }
                let global = args.starts_with("--global ");
                let content = if global {
                    args.strip_prefix("--global ").unwrap_or(args).to_owned()
                } else {
                    args.to_owned()
                };
                session
                    .handle
                    .cmd_tx
                    .send(AgentCommand::Remember { content, global })
                    .map_err(|_| AcpError::ChannelClosed)?;
                "Remembered.".to_owned()
            }
            "forget" => {
                if args.is_empty() {
                    return Ok(Some("Usage: /forget <keyword>".to_owned()));
                }
                session
                    .handle
                    .cmd_tx
                    .send(AgentCommand::Forget {
                        keyword: args.to_owned(),
                    })
                    .map_err(|_| AcpError::ChannelClosed)?;
                "Forgotten.".to_owned()
            }
            "memory" => {
                session
                    .handle
                    .cmd_tx
                    .send(AgentCommand::ShowMemory)
                    .map_err(|_| AcpError::ChannelClosed)?;
                "Loading memories...".to_owned()
            }
            "background" => {
                if args.is_empty() {
                    return Ok(Some("Usage: /background <task description>".to_owned()));
                }
                session
                    .handle
                    .cmd_tx
                    .send(AgentCommand::Background {
                        task: args.to_owned(),
                    })
                    .map_err(|_| AcpError::ChannelClosed)?;
                "Background task started.".to_owned()
            }
            "context" => {
                session
                    .handle
                    .cmd_tx
                    .send(AgentCommand::RefreshContextStats)
                    .map_err(|_| AcpError::ChannelClosed)?;
                "Refreshing context stats...".to_owned()
            }
            "help" => {
                let commands = self.build_available_commands();
                let mut help = String::from("Available commands:\n\n");
                for cmd in &commands {
                    help.push_str(&format!("  {}  — {}\n", cmd.name, cmd.description));
                }
                help
            }
            "diff" => {
                let output = std::process::Command::new("git")
                    .args(["diff", "--stat"])
                    .current_dir(&self.working_dir)
                    .output();
                match output {
                    Ok(out) => {
                        let stdout = String::from_utf8_lossy(&out.stdout);
                        if stdout.is_empty() {
                            "No changes.".to_owned()
                        } else {
                            stdout.to_string()
                        }
                    }
                    Err(e) => format!("Failed to run git diff: {e}"),
                }
            }
            "plan" => {
                self.apply_mode(PLAN_MODE_ID).await?;
                self.send_session_update(SessionUpdate::CurrentModeUpdate {
                    current_mode_id: self.current_mode_id.clone(),
                })
                .await?;
                self.send_session_update(SessionUpdate::ConfigOptionUpdate {
                    config_options: build_config_options(&self.config, &self.current_mode_id),
                })
                .await?;
                "Switched to Plan mode.".to_owned()
            }
            "build" | "code" => {
                self.apply_mode(DEFAULT_MODE_ID).await?;
                self.send_session_update(SessionUpdate::CurrentModeUpdate {
                    current_mode_id: self.current_mode_id.clone(),
                })
                .await?;
                self.send_session_update(SessionUpdate::ConfigOptionUpdate {
                    config_options: build_config_options(&self.config, &self.current_mode_id),
                })
                .await?;
                "Switched to Default mode.".to_owned()
            }
            "status" => {
                let provider = &self.config.default_provider;
                let model = self
                    .config
                    .providers
                    .get(provider)
                    .map(|p| p.model.as_str())
                    .unwrap_or("unknown");
                format!(
                    "Provider: {provider}\nModel: {model}\nDirectory: {}\nMode: {}",
                    self.working_dir.display(),
                    self.current_mode_id
                )
            }
            "config" => {
                let config_path = dirs::home_dir()
                    .map(|h| h.join(".atomcode/config.toml"))
                    .unwrap_or_default();
                format!("Config: {}", config_path.display())
            }
            "cost" => {
                let total = session.total_prompt_tokens + session.total_completion_tokens;
                format!(
                    "Token usage:\n  Prompt: {}\n  Completion: {}\n  Total: {}",
                    session.total_prompt_tokens, session.total_completion_tokens, total
                )
            }
            "model" | "resume" | "init" => {
                // These are handled by the client (Happy) via RPC methods.
                return Ok(Some(format!(
                    "/{cmd} is handled by the client UI. Use the menu or settings panel."
                )));
            }
            _ => {
                // Check if it's a skill invocation — pass through to agent.
                if let Some(session) = &self.session {
                    if let Ok(registry) = session.handle.skill_registry.read() {
                        if registry.user_invocable().any(|s| s.name == cmd) {
                            return Ok(None); // Fall through to agent.
                        }
                    }
                }
                return Ok(None); // Unrecognized — fall through to agent.
            }
        };

        Ok(Some(feedback))
    }

    // ── Helpers ──────────────────────────────────────────────────────────

    /// Build the list of available slash commands from built-in commands
    /// and user-installed skills.
    fn build_available_commands(&self) -> Vec<AcpCommand> {
        let mut commands = Vec::new();

        // Built-in commands.
        let builtins: &[(&str, &str)] = &[
            ("compact", "Compress conversation context"),
            ("clear", "Clear conversation history"),
            ("session", "Start a new session (clears conversation)"),
            ("help", "Show available commands"),
            ("init", "Initialize project instructions"),
            ("config", "Show config path"),
            ("model", "Switch AI model"),
            ("cost", "Show token usage and cost"),
            ("memory", "Show or manage memory files"),
            ("remember", "Save a fact to memory"),
            ("forget", "Remove matching memories"),
            ("context", "Show context budget breakdown"),
            ("resume", "Resume a previous session"),
            ("cd", "Change working directory"),
            ("background", "Run a task in the background"),
            ("diff", "Show git diff"),
            ("plan", "Switch to Plan mode (read-only)"),
            ("build", "Switch to Build mode (full execution)"),
            ("status", "Show session status"),
        ];

        for (id, desc) in builtins {
            commands.push(AcpCommand {
                name: format!("/{}", id),
                description: desc.to_string(),
                argument_hint: None,
            });
        }

        // User-installed skills (from SkillRegistry).
        if let Some(session) = &self.session {
            if let Ok(registry) = session.handle.skill_registry.read() {
                for skill in registry.user_invocable() {
                    commands.push(AcpCommand {
                        name: format!("/{}", skill.name),
                        description: skill.description.clone(),
                        argument_hint: skill.argument_hint.clone(),
                    });
                }
            }
        }

        commands
    }

    /// Send a `session/update` notification to the client.
    async fn send_session_update(&mut self, update: SessionUpdate) -> Result<(), AcpError> {
        let session = match &self.session {
            Some(s) => s,
            None => return Ok(()), // No session — discard silently.
        };

        let params = serde_json::json!({
            "sessionId": session.session_id,
            "update": serde_json::to_value(&update)?,
        });

        let msg = JsonRpcMessage::notification("session/update", Some(params));
        self.transport.write_message(&msg).await?;
        Ok(())
    }

    /// Send the deferred `session/prompt` response on TurnComplete / TurnCancelled.
    async fn send_prompt_response(
        &mut self,
        stop_reason: crate::agent::TurnStopReason,
    ) -> Result<(), AcpError> {
        let session = self.session.as_mut().ok_or(AcpError::NoActiveSession)?;

        let rpc_id = match session.pending_prompt_id.take() {
            Some(id) => id,
            None => {
                // No pending prompt — turn completed without a prompt
                // (e.g. agent self-started). Ignore.
                return Ok(());
            }
        };

        let result = PromptResult {
            stop_reason: Some(map_stop_reason(stop_reason).to_owned()),
        };

        let resp = JsonRpcMessage::success_response(rpc_id, serde_json::to_value(result)?);
        self.transport.write_message(&resp).await?;
        Ok(())
    }
}

// ── Free helpers ──────────────────────────────────────────────────────────

fn event_debug_name(event: &AgentEvent) -> &'static str {
    match event {
        AgentEvent::TextDelta(_) => "TextDelta",
        AgentEvent::ReasoningDelta(_) => "ReasoningDelta",
        AgentEvent::ToolCallStarted { .. } => "ToolCallStarted",
        AgentEvent::ToolOutputChunk { .. } => "ToolOutputChunk",
        AgentEvent::ToolCallResult { .. } => "ToolCallResult",
        AgentEvent::ToolCallStreaming { .. } => "ToolCallStreaming",
        AgentEvent::ApprovalNeeded { .. } => "ApprovalNeeded",
        AgentEvent::TurnComplete { .. } => "TurnComplete",
        AgentEvent::TurnCancelled { .. } => "TurnCancelled",
        AgentEvent::Error(_) => "Error",
        AgentEvent::BackgroundComplete { .. } => "BackgroundComplete",
        AgentEvent::TokenUsage(_) => "TokenUsage",
        AgentEvent::PhaseChange(_) => "PhaseChange",
        AgentEvent::SubAgentProgress { .. } => "SubAgentProgress",
        AgentEvent::WorkingDirChanged(_) => "WorkingDirChanged",
        AgentEvent::ContextStats { .. } => "ContextStats",
    }
}

fn prompt_block_to_text(block: &ContentBlock) -> Option<String> {
    match block {
        ContentBlock::Text { text } => Some(text.clone()),
        ContentBlock::ResourceLink {
            uri,
            name,
            title,
            description,
            ..
        } => {
            let label = title.as_deref().unwrap_or(name);
            let mut text = format!("[context: {label}]\n{uri}");
            if let Some(description) = description {
                text.push_str(&format!("\n{description}"));
            }
            Some(text)
        }
        ContentBlock::Resource { resource } => match resource {
            EmbeddedResource::Text { uri, text, .. } => Some(format!("[context: {uri}]\n{text}")),
            EmbeddedResource::Blob { uri, mime_type, .. } => {
                Some(format!("[context: {uri}]\n(binary resource: {mime_type})"))
            }
        },
        ContentBlock::Image { uri, url, .. } => uri
            .as_ref()
            .or(url.as_ref())
            .map(|image_uri| format!("[image: {image_uri}]")),
    }
}

fn generate_session_title(user_text: &str) -> String {
    let trimmed = user_text.trim();
    let first_line = trimmed.lines().next().unwrap_or(trimmed);
    let chars: Vec<char> = first_line.chars().collect();
    if chars.len() <= 30 {
        first_line.to_owned()
    } else {
        chars[..27].iter().collect::<String>() + "..."
    }
}

fn normalize_mode_id(mode_id: &str) -> Result<&'static str, AcpError> {
    match mode_id {
        DEFAULT_MODE_ID | LEGACY_CODE_MODE_ID => Ok(DEFAULT_MODE_ID),
        PLAN_MODE_ID => Ok(PLAN_MODE_ID),
        AUTO_MODE_ID => Ok(AUTO_MODE_ID),
        ACCEPT_EDITS_MODE_ID => Ok(ACCEPT_EDITS_MODE_ID),
        BYPASS_MODE_ID => Ok(BYPASS_MODE_ID),
        other => Err(AcpError::Protocol(format!("unknown mode: {other}"))),
    }
}

fn build_modes(current_mode_id: &str) -> Modes {
    let current_mode_id = normalize_mode_id(current_mode_id).unwrap_or(DEFAULT_MODE_ID);

    Modes {
        available_modes: vec![
            Mode {
                id: DEFAULT_MODE_ID.into(),
                name: "Default".into(),
                description: Some("Normal coding mode — read, write, and execute.".into()),
            },
            Mode {
                id: PLAN_MODE_ID.into(),
                name: "Plan".into(),
                description: Some(
                    "Read-only exploration mode — no file edits or commands.".into(),
                ),
            },
            Mode {
                id: AUTO_MODE_ID.into(),
                name: "Auto".into(),
                description: Some("Autonomous mode — all tool calls auto-approved.".into()),
            },
            Mode {
                id: ACCEPT_EDITS_MODE_ID.into(),
                name: "Accept Edits".into(),
                description: Some(
                    "File edits auto-approved, other tools require confirmation.".into(),
                ),
            },
            Mode {
                id: BYPASS_MODE_ID.into(),
                name: "Bypass Permissions".into(),
                description: Some(
                    "All tool calls auto-approved — no permission prompts.".into(),
                ),
            },
        ],
        current_mode_id: current_mode_id.into(),
    }
}

/// Parse `/command args...` or `//command args...` from user input.
/// Happy uses `//` prefix for agent commands (vs `/` for client commands).
fn parse_slash_command(text: &str) -> Option<(String, String)> {
    let trimmed = text.trim();
    if !trimmed.starts_with('/') {
        return None;
    }
    // Strip leading slashes (Happy sends // for agent commands).
    let stripped = trimmed.trim_start_matches('/');
    if stripped.is_empty() {
        return None;
    }
    // Reject file paths: if the first segment looks like a directory.
    let first_char = stripped.chars().next()?;
    if first_char.is_uppercase() || stripped.starts_with("tmp/") || stripped.starts_with("var/")
        || stripped.starts_with("home/") || stripped.starts_with("etc/") || stripped.starts_with("opt/")
    {
        return None;
    }
    let (cmd, args) = match stripped.find(|c: char| c.is_whitespace()) {
        Some(pos) => (&stripped[..pos], stripped[pos..].trim()),
        None => (stripped, ""),
    };
    // Command must be ASCII alphanumeric + _/-/:
    if cmd.is_empty()
        || !cmd
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-' || c == ':')
    {
        return None;
    }
    Some((cmd.to_owned(), args.to_owned()))
}

fn build_config_options(config: &Config, current_mode_id: &str) -> Vec<ConfigOption> {
    let current_mode_id = normalize_mode_id(current_mode_id).unwrap_or(DEFAULT_MODE_ID);
    let mut model_options = Vec::new();
    let mut current_model = String::new();

    for (name, pc) in &config.providers {
        let display = if name == &config.default_provider {
            current_model = format!("{}/{}", name, pc.model);
            format!("{} (default)", pc.model)
        } else {
            pc.model.clone()
        };
        model_options.push(ConfigSelectOption {
            value: format!("{}/{}", name, pc.model),
            name: display,
            description: Some(format!("Provider: {}", name)),
        });
    }

    if current_model.is_empty() {
        if let Some(opt) = model_options.first() {
            current_model = opt.value.clone();
        }
    }

    vec![
        ConfigOption {
            id: "mode".into(),
            name: "Mode".into(),
            option_type: "select".into(),
            category: Some("mode".into()),
            options: Some(
                build_modes(current_mode_id)
                    .available_modes
                    .into_iter()
                    .map(|mode| ConfigSelectOption {
                        value: mode.id,
                        name: mode.name,
                        description: mode.description,
                    })
                    .collect(),
            ),
            current_value: current_mode_id.into(),
        },
        ConfigOption {
            id: "model".into(),
            name: "Model".into(),
            option_type: "select".into(),
            category: Some("model".into()),
            options: Some(model_options),
            current_value: current_model,
        },
    ]
}

fn build_model_state(config: &Config) -> ModelState {
    let mut models = Vec::new();
    let mut current = String::new();

    for (name, pc) in &config.providers {
        let model_id = format!("{}/{}", name, pc.model);
        if name == &config.default_provider {
            current = model_id.clone();
        }
        models.push(ModelInfo {
            model_id,
            name: pc.model.clone(),
            description: Some(format!("Provider: {}", name)),
        });
    }

    if current.is_empty() {
        if let Some(m) = models.first() {
            current = m.model_id.clone();
        }
    }

    ModelState {
        available_models: models,
        current_model_id: current,
    }
}

/// Parse MCP server configs from the JSON array sent by ACP clients (e.g. Happy).
///
/// Expected format per entry:
/// ```json
/// { "name": "happy", "command": "/path/to/binary", "args": ["--url", "..."], "env": [] }
/// ```
/// `env` may be an array of `{"name":"K","value":"V"}` objects (ACP/Happy format),
/// legacy `{"key":"K","value":"V"}` objects,
/// or a plain `{"K":"V"}` object.
fn parse_mcp_servers(servers_json: &[Value]) -> Vec<McpServerConfig> {
    servers_json
        .iter()
        .filter_map(|s| {
            let name = s.get("name")?.as_str()?.to_owned();
            match s.get("type").and_then(|v| v.as_str()) {
                Some("http") => {
                    let url = s.get("url")?.as_str()?.to_owned();
                    let headers = parse_name_value_map(s.get("headers"));
                    Some(McpServerConfig {
                        name,
                        disabled: false,
                        config: McpTransportConfig::Http {
                            url,
                            headers,
                            timeout_ms: None,
                        },
                    })
                }
                Some("sse") => None,
                _ => {
                    let command = s.get("command")?.as_str()?.to_owned();
                    let args: Vec<String> = s
                        .get("args")
                        .and_then(|a| a.as_array())
                        .map(|a| {
                            a.iter()
                                .filter_map(|v| v.as_str().map(String::from))
                                .collect()
                        })
                        .unwrap_or_default();
                    let env = parse_name_value_map(s.get("env"));

                    Some(McpServerConfig {
                        name,
                        disabled: false,
                        config: McpTransportConfig::Stdio {
                            command,
                            args,
                            env,
                            timeout_ms: None,
                        },
                    })
                }
            }
        })
        .collect()
}

fn parse_name_value_map(value: Option<&Value>) -> BTreeMap<String, String> {
    match value {
        Some(Value::Array(arr)) => arr
            .iter()
            .filter_map(|item| {
                let key = item
                    .get("name")
                    .or_else(|| item.get("key"))?
                    .as_str()?
                    .to_owned();
                let value = item.get("value")?.as_str()?.to_owned();
                Some((key, value))
            })
            .collect(),
        Some(Value::Object(obj)) => obj
            .iter()
            .filter_map(|(k, v)| Some((k.clone(), v.as_str()?.to_owned())))
            .collect(),
        _ => BTreeMap::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn test_config() -> Config {
        toml::from_str(
            r#"
            default_provider = "openai"

            [providers.openai]
            type = "openai"
            api_key = "sk-test"
            model = "gpt-4o"

            [providers.local]
            type = "openai"
            api_key = "local-test"
            model = "mimo-v2.5-pro"
            "#,
        )
        .unwrap()
    }

    #[test]
    fn build_config_options_includes_mode_selector() {
        let options = build_config_options(&test_config(), "default");
        assert!(options.iter().any(|option| {
            option.id == "mode"
                && option.category.as_deref() == Some("mode")
                && option.current_value == "default"
        }));
    }

    #[test]
    fn build_modes_uses_happy_default_mode_id() {
        let modes = build_modes("default");
        let ids = modes
            .available_modes
            .iter()
            .map(|mode| mode.id.as_str())
            .collect::<Vec<_>>();

        assert_eq!(modes.current_mode_id, "default");
        assert_eq!(
            ids,
            vec!["default", "plan", "auto", "accept-edits", "bypass-permissions"]
        );
    }

    #[test]
    fn normalize_mode_id_accepts_extended_modes() {
        assert_eq!(normalize_mode_id("auto").unwrap(), "auto");
        assert_eq!(normalize_mode_id("accept-edits").unwrap(), "accept-edits");
        assert_eq!(
            normalize_mode_id("bypass-permissions").unwrap(),
            "bypass-permissions"
        );
        assert!(normalize_mode_id("unknown").is_err());
    }

    #[test]
    fn normalize_mode_id_legacy_code_maps_to_default() {
        assert_eq!(normalize_mode_id("code").unwrap(), "default");
    }

    #[test]
    fn parse_slash_command_basic() {
        let (cmd, args) = parse_slash_command("/compact").unwrap();
        assert_eq!(cmd, "compact");
        assert_eq!(args, "");
    }

    #[test]
    fn parse_slash_command_with_args() {
        let (cmd, args) = parse_slash_command("/remember hello world").unwrap();
        assert_eq!(cmd, "remember");
        assert_eq!(args, "hello world");
    }

    #[test]
    fn parse_slash_command_double_slash() {
        let (cmd, args) = parse_slash_command("//cost").unwrap();
        assert_eq!(cmd, "cost");
        assert_eq!(args, "");
    }

    #[test]
    fn parse_slash_command_rejects_paths() {
        assert!(parse_slash_command("/Users/me/file.txt").is_none());
        assert!(parse_slash_command("/tmp/test").is_none());
    }

    #[test]
    fn parse_slash_command_rejects_non_slash() {
        assert!(parse_slash_command("hello world").is_none());
    }

    #[test]
    fn parse_mcp_servers_accepts_happy_env_name_value_pairs() {
        let configs = parse_mcp_servers(&[json!({
            "name": "happy",
            "command": "/bin/echo",
            "args": ["ok"],
            "env": [{"name": "TOKEN", "value": "secret"}]
        })]);

        let McpTransportConfig::Stdio { env, .. } = &configs[0].config else {
            panic!("expected stdio MCP config");
        };
        assert_eq!(env.get("TOKEN").map(String::as_str), Some("secret"));
    }

    #[test]
    fn parse_mcp_servers_accepts_http_servers_when_type_is_http() {
        let configs = parse_mcp_servers(&[json!({
            "type": "http",
            "name": "docs",
            "url": "https://mcp.example.test/mcp",
            "headers": [{"name": "Authorization", "value": "Bearer token"}]
        })]);

        let McpTransportConfig::Http { url, headers, .. } = &configs[0].config else {
            panic!("expected http MCP config");
        };
        assert_eq!(url, "https://mcp.example.test/mcp");
        assert_eq!(
            headers.get("Authorization").map(String::as_str),
            Some("Bearer token")
        );
    }
}

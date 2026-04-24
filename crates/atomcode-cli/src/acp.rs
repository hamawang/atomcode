//! Agent Client Protocol (ACP) — JSON-RPC over stdio for editors and IDEs that speak ACP.
//!
//! Run: `atomcode acp` (configure the client to launch this binary with the `acp` subcommand).

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use agent_client_protocol::{
    self as acp, on_receive_dispatch, on_receive_notification, on_receive_request, Agent,
    ByteStreams, Client, ConnectionTo, Dispatch,
};
use atomcode_core::config::Config;
use atomcode_core::conversation::Conversation;
use atomcode_core::provider;
use atomcode_core::session::{Session, SessionId, SessionManager};
use atomcode_core::tool;
use atomcode_core::turn::event::{TurnEvent, TurnResult};
use atomcode_core::turn::permission::{AutoPermissionDecider, AutoPermissionMode};
use atomcode_core::turn::runner::TurnRunner;
use tokio::sync::{oneshot, Mutex, RwLock};
use tokio_util::compat::{TokioAsyncReadCompatExt as _, TokioAsyncWriteCompatExt as _};
use tokio_util::sync::CancellationToken;

type NotifyTx =
    tokio::sync::mpsc::UnboundedSender<(
        acp::schema::SessionNotification,
        oneshot::Sender<acp::Result<()>>,
    )>;

struct AcpSession {
    working_dir: PathBuf,
    /// Shared with [`TurnRunner`] task.
    conversation: Arc<Mutex<Conversation>>,
    /// Persisted AtomCode session (same storage as TUI/daemon).
    persist: Session,
    /// Active `[providers.<name>]` key for this ACP session (see `~/.atomcode/config.toml`).
    provider_key: String,
    /// Sticky ACP session mode id (`agent` or `codingplan`).
    mode_id: String,
}

pub struct AtomCodeAcpAgent {
    notify_tx: NotifyTx,
    /// Shared so CodingPlan (`session/set_mode` → `codingplan`) can refresh after disk write.
    config: Arc<RwLock<Config>>,
    /// Map key: `SessionId` string form
    sessions: Arc<RwLock<HashMap<String, Arc<Mutex<AcpSession>>>>>,
    cancel_tokens: Arc<RwLock<HashMap<String, CancellationToken>>>,
    /// Per-session lock to serialize CodingPlan sync and avoid TOCTOU races.
    codingplan_sync_locks: Arc<RwLock<HashMap<String, Arc<Mutex<()>>>>>,
    /// Stateless tool registry shared by all prompts.
    shared_tools: Arc<tool::ToolRegistry>,
}

impl AtomCodeAcpAgent {
    fn build_shared_tool_registry() -> Arc<tool::ToolRegistry> {
        let mut tool_registry = tool::ToolRegistry::new();
        tool_registry.register(Box::new(tool::read::ReadFileTool));
        tool_registry.register(Box::new(tool::write::WriteFileTool));
        tool_registry.register(Box::new(tool::edit::EditFileTool));
        tool_registry.register(Box::new(tool::search_replace::SearchReplaceTool));
        tool_registry.register(Box::new(tool::list_dir::ListDirTool));
        tool_registry.register(Box::new(tool::glob::GlobTool));
        tool_registry.register(Box::new(tool::grep::GrepTool));
        tool_registry.register(Box::new(tool::bash::BashTool));
        tool_registry.register(Box::new(tool::web_search::WebSearchTool));
        tool_registry.register(Box::new(tool::web_fetch::WebFetchTool));
        // Graph/index-powered read/search tools.
        tool_registry.register(Box::new(tool::list_symbols::ListSymbolsTool));
        tool_registry.register(Box::new(tool::read_symbol::ReadSymbolTool));
        tool_registry.register(Box::new(tool::find_references::FindReferencesTool));
        tool_registry.register(Box::new(tool::file_deps::FileDependenciesTool));
        tool_registry.register(Box::new(tool::blast_radius::BlastRadiusTool));
        tool_registry.register(Box::new(tool::trace_callers::TraceCallersTool));
        tool_registry.register(Box::new(tool::trace_callees::TraceCalleesTool));
        tool_registry.register(Box::new(tool::trace_chain::TraceChainTool));
        Arc::new(tool_registry)
    }

    fn resolve_session_working_dir(cwd: &Path) -> acp::Result<PathBuf> {
        match std::fs::canonicalize(cwd) {
            Ok(path) => Ok(path),
            Err(canon_err) => {
                if cwd.is_absolute() {
                    eprintln!(
                        "[atomcode acp] warning: canonicalize failed for '{}', using absolute path as-is: {canon_err}",
                        cwd.display()
                    );
                    return Ok(cwd.to_path_buf());
                }

                let base = std::env::current_dir().map_err(|current_dir_err| {
                    acp::Error::invalid_params().data(format!(
                        "failed to resolve relative cwd '{}': canonicalize error: {canon_err}; current_dir error: {current_dir_err}",
                        cwd.display()
                    ))
                })?;
                let fallback = base.join(cwd);
                eprintln!(
                    "[atomcode acp] warning: canonicalize failed for '{}', using absolute fallback '{}': {canon_err}",
                    cwd.display(),
                    fallback.display()
                );
                Ok(fallback)
            }
        }
    }

    async fn persist_session_best_effort(&self, session_arc: &Arc<Mutex<AcpSession>>) {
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

    fn new(notify_tx: NotifyTx, config: Arc<RwLock<Config>>) -> Self {
        Self {
            notify_tx,
            config,
            sessions: Arc::new(RwLock::new(HashMap::new())),
            cancel_tokens: Arc::new(RwLock::new(HashMap::new())),
            codingplan_sync_locks: Arc::new(RwLock::new(HashMap::new())),
            shared_tools: Self::build_shared_tool_registry(),
        }
    }

    async fn codingplan_lock_for_session(&self, sid: &str) -> Arc<Mutex<()>> {
        {
            let locks = self.codingplan_sync_locks.read().await;
            if let Some(lock) = locks.get(sid) {
                return lock.clone();
            }
        }

        let mut locks = self.codingplan_sync_locks.write().await;
        locks
            .entry(sid.to_string())
            .or_insert_with(|| Arc::new(Mutex::new(())))
            .clone()
    }

    async fn send_update(
        &self,
        session_id: &str,
        update: acp::schema::SessionUpdate,
    ) -> acp::Result<()> {
        let (tx, rx) = oneshot::channel();
        self.notify_tx
            .send((
                acp::schema::SessionNotification::new(
                    acp::schema::SessionId::new(session_id.to_string()),
                    update,
                ),
                tx,
            ))
            .map_err(|e| {
                acp::Error::into_internal_error(std::io::Error::new(
                    std::io::ErrorKind::BrokenPipe,
                    format!("ACP notify channel closed: {e}"),
                ))
            })?;
        rx.await
            .map_err(|_| acp::Error::internal_error().data("ACP notify waiter dropped"))??;
        Ok(())
    }

    fn extract_user_text(prompt: &[acp::schema::ContentBlock]) -> String {
        let mut out = String::new();
        for block in prompt {
            match block {
                acp::schema::ContentBlock::Text(t) => {
                    if !out.is_empty() {
                        out.push('\n');
                    }
                    out.push_str(&t.text);
                }
                acp::schema::ContentBlock::Image(_) => {
                    if !out.is_empty() {
                        out.push('\n');
                    }
                    out.push_str("[image]");
                }
                acp::schema::ContentBlock::Audio(_) => {
                    if !out.is_empty() {
                        out.push('\n');
                    }
                    out.push_str("[audio]");
                }
                acp::schema::ContentBlock::ResourceLink(r) => {
                    if !out.is_empty() {
                        out.push('\n');
                    }
                    out.push_str(&r.uri);
                }
                acp::schema::ContentBlock::Resource(_) => {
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
fn acp_tool_kind(tool_name: &str) -> acp::schema::ToolKind {
    match tool_name {
        "read_file" | "list_directory" | "list_symbols" | "read_symbol" => {
            acp::schema::ToolKind::Read
        }
        "write_file" | "edit_file" | "search_replace" => acp::schema::ToolKind::Edit,
        "grep"
        | "glob"
        | "web_search"
        | "find_references"
        | "file_dependencies"
        | "blast_radius"
        | "trace_callers"
        | "trace_callees"
        | "trace_chain" => acp::schema::ToolKind::Search,
        "web_fetch" => acp::schema::ToolKind::Fetch,
        "bash" => acp::schema::ToolKind::Execute,
        _ => acp::schema::ToolKind::Other,
    }
}

/// Best-effort file/directory paths for ACP "follow-along" (`ToolCall.locations`).
fn acp_tool_locations(tool_name: &str, arguments: &str) -> Vec<acp::schema::ToolCallLocation> {
    let Ok(v) = serde_json::from_str::<serde_json::Value>(arguments) else {
        return Vec::new();
    };
    let path_str: Option<&str> = match tool_name {
        "read_file" | "write_file" | "edit_file" => v.get("file_path").and_then(|x| x.as_str()),
        "list_symbols" | "read_symbol" => v.get("file_path").and_then(|x| x.as_str()),
        "search_replace" => v.get("path").and_then(|x| x.as_str()),
        "grep" | "glob" | "list_directory" => v.get("path").and_then(|x| x.as_str()),
        "file_dependencies" | "blast_radius" => v.get("file").and_then(|x| x.as_str()),
        "find_references" => v.get("path").and_then(|x| x.as_str()),
        _ => None,
    };
    path_str
        .filter(|s| !s.is_empty())
        .map(|s| vec![acp::schema::ToolCallLocation::new(PathBuf::from(s))])
        .unwrap_or_default()
}

/// [`session/set_config_option`] id for switching the active provider (model stack).
const ACP_PROVIDER_CONFIG_ID: &str = "atomcode.provider";
/// Compatibility id used by some hosts for model selection.
const ACP_MODEL_CONFIG_ID: &str = "model";
/// Compatibility id used by some hosts for mode selection.
const ACP_MODE_CONFIG_ID: &str = "mode";

/// Normal LLM / 工具调用模式（与 TUI 默认聊天一致）。
const ACP_MODE_AGENT: &str = "agent";
/// AtomGit CodingPlan：申领与按额度同步模型（与 `/codingplan`、`atomcode codingplan` 一致）。
const ACP_MODE_CODINGPLAN: &str = "codingplan";
const ACP_SESSION_ID_MAX_RETRIES: usize = 16;

fn acp_is_agent_mode(mode_id: &str) -> bool {
    mode_id == ACP_MODE_AGENT
}

fn acp_canonical_mode_id(mode_id: &str) -> Option<&'static str> {
    if acp_is_agent_mode(mode_id) {
        Some(ACP_MODE_AGENT)
    } else if mode_id == ACP_MODE_CODINGPLAN {
        Some(ACP_MODE_CODINGPLAN)
    } else {
        None
    }
}

fn acp_default_mode_id(config: &Config) -> &'static str {
    if config.providers.is_empty() {
        ACP_MODE_CODINGPLAN
    } else {
        ACP_MODE_AGENT
    }
}

fn acp_available_session_modes() -> Vec<acp::schema::SessionMode> {
    vec![
        acp::schema::SessionMode::new(ACP_MODE_AGENT, "Agent").description("智能体"),
        acp::schema::SessionMode::new(ACP_MODE_CODINGPLAN, "Coding Plan").description("深度思考"),
    ]
}

/// `current_mode_id` hints first-time users toward CodingPlan when no providers exist yet.
fn acp_session_modes_state(current_mode_id: &str) -> acp::schema::SessionModeState {
    let current = acp_canonical_mode_id(current_mode_id).unwrap_or(ACP_MODE_AGENT);
    acp::schema::SessionModeState::new(current, acp_available_session_modes())
}

/// Hints for hosts that read `initialize` `_meta` (optional; session modes still come from `session/new`).
fn acp_initialize_meta() -> acp::schema::Meta {
    let mut m = serde_json::Map::new();
    m.insert(
        "atomcode".to_string(),
        serde_json::json!({
            "supportsSessionSetMode": true,
            "sessionModeIds": [ACP_MODE_AGENT, ACP_MODE_CODINGPLAN],
        }),
    );
    m
}

/// Pick `[providers.*]` key for a new or refreshed session from global config.
fn acp_resolve_session_provider_key(config: &Config) -> String {
    if config.providers.is_empty() {
        return String::new();
    }
    let def = config.default_provider.trim();
    if !def.is_empty() && config.providers.contains_key(def) {
        return def.to_string();
    }
    let mut keys: Vec<String> = config.providers.keys().cloned().collect();
    keys.sort();
    keys.into_iter().next().unwrap_or_default()
}

/// Build ACP session model selector from `config.toml` `[providers.*]` entries.
fn acp_provider_config_option(
    config: &Config,
    current: &str,
) -> Option<acp::schema::SessionConfigOption> {
    let mut keys: Vec<String> = config.providers.keys().cloned().collect();
    keys.sort();
    if keys.is_empty() {
        return None;
    }
    let current_value = if keys.iter().any(|k| k == current) {
        current.to_string()
    } else {
        keys[0].clone()
    };
    let select_opts: Vec<acp::schema::SessionConfigSelectOption> = keys
        .into_iter()
.map(|k| {
            acp::schema::SessionConfigSelectOption::new(k.clone(), k.clone())
        })
        .collect();
    Some(
        acp::schema::SessionConfigOption::select(
            ACP_MODEL_CONFIG_ID,
            "Model",
            acp::schema::SessionConfigValueId::new(current_value.as_str()),
            select_opts,
        )
        .category(acp::schema::SessionConfigOptionCategory::Model)
        .description("Maps to a [providers.<name>] block in ~/.atomcode/config.toml."),
    )
}

fn acp_mode_config_option(current_mode: &str) -> acp::schema::SessionConfigOption {
    let current = acp_canonical_mode_id(current_mode).unwrap_or(ACP_MODE_AGENT);
    let mode_opts = vec![
        acp::schema::SessionConfigSelectOption::new(ACP_MODE_AGENT, "Agent"),
        acp::schema::SessionConfigSelectOption::new(ACP_MODE_CODINGPLAN, "CodingPlan"),
    ];
    acp::schema::SessionConfigOption::select(
        ACP_MODE_CONFIG_ID,
        "Mode",
        acp::schema::SessionConfigValueId::new(current),
        mode_opts,
    )
    .category(acp::schema::SessionConfigOptionCategory::Mode)
    .description("Controls how the agent executes tasks.")
}

fn acp_session_models_state(
    config: &Config,
    current_provider: &str,
) -> Option<acp::schema::SessionModelState> {
    let mut keys: Vec<String> = config.providers.keys().cloned().collect();
    keys.sort();
    if keys.is_empty() {
        return None;
    }
    let current = if keys.iter().any(|k| k == current_provider) {
        current_provider.to_string()
    } else {
        keys[0].clone()
    };
    let models = keys
        .into_iter()
.map(|k| acp::schema::ModelInfo::new(k.clone(), k.clone()))
        .collect();
    Some(acp::schema::SessionModelState::new(current, models))
}

fn acp_session_config_options(
    config: &Config,
    current_provider: &str,
    current_mode: &str,
) -> Vec<acp::schema::SessionConfigOption> {
    let mut out = vec![acp_mode_config_option(current_mode)];
    if let Some(model_opt) = acp_provider_config_option(config, current_provider) {
        out.push(model_opt);
    }
    out
}

impl AtomCodeAcpAgent {
    async fn initialize(
        &self,
        arguments: acp::schema::InitializeRequest,
    ) -> acp::Result<acp::schema::InitializeResponse> {
        Ok(
            acp::schema::InitializeResponse::new(arguments.protocol_version)
                .agent_capabilities(
                    acp::schema::AgentCapabilities::new()
                        .load_session(true)
                        .session_capabilities(
                            acp::schema::SessionCapabilities::new()
                                .close(acp::schema::SessionCloseCapabilities::new()),
                        ),
                )
                .agent_info(
                    acp::schema::Implementation::new("atomcode", env!("CARGO_PKG_VERSION"))
                        .title("AtomCode"),
                )
                .meta(acp_initialize_meta()),
        )
    }

    async fn authenticate(
        &self,
        _arguments: acp::schema::AuthenticateRequest,
    ) -> acp::Result<acp::schema::AuthenticateResponse> {
        Ok(acp::schema::AuthenticateResponse::default())
    }

    async fn new_session(
        &self,
        args: acp::schema::NewSessionRequest,
    ) -> acp::Result<acp::schema::NewSessionResponse> {
        let working_dir = Self::resolve_session_working_dir(&args.cwd)?;

        let (provider_key, mode_id, opts, models) = {
            let cfg = self.config.read().await;
            let pk = acp_resolve_session_provider_key(&cfg);
            let mode = acp_default_mode_id(&cfg).to_string();
            let o = acp_session_config_options(&cfg, &pk, &mode);
            let m = acp_session_models_state(&cfg, &pk);
            (pk, mode, o, m)
        };

        let conversation = Arc::new(Mutex::new(Conversation::new()));
        let persist = Session::new(working_dir.clone());

        let inner = Arc::new(Mutex::new(AcpSession {
            working_dir,
            conversation: conversation.clone(),
            persist,
            provider_key: provider_key.clone(),
            mode_id: mode_id.clone(),
        }));

        let mut sessions = self.sessions.write().await;
        let mut sid: Option<String> = None;
        for _ in 0..ACP_SESSION_ID_MAX_RETRIES {
            let candidate = uuid::Uuid::new_v4().to_string();
            if !sessions.contains_key(&candidate) {
                sid = Some(candidate);
                break;
            }
        }
        let sid = sid.ok_or_else(|| {
            acp::Error::internal_error().data(format!(
                "failed to allocate unique session id after {ACP_SESSION_ID_MAX_RETRIES} attempts"
            ))
        })?;
        sessions.insert(sid.clone(), inner);
        drop(sessions);

        Ok(
            acp::schema::NewSessionResponse::new(acp::schema::SessionId::new(sid))
                .modes(Some(acp_session_modes_state(&mode_id)))
                .models(models)
                .config_options(Some(opts)),
        )
    }

    async fn prompt(
        &self,
        args: acp::schema::PromptRequest,
    ) -> acp::Result<acp::schema::PromptResponse> {
        let sid_key = args.session_id.to_string();
        let user_text = Self::extract_user_text(&args.prompt);
        if user_text.is_empty() {
            return Ok(acp::schema::PromptResponse::new(
                acp::schema::StopReason::EndTurn,
            ));
        }

        let session_arc = {
            let sessions = self.sessions.read().await;
            sessions
                .get(&sid_key)
                .cloned()
                .ok_or_else(acp::Error::invalid_params)?
        };

        let (current_mode, provider_key, working_dir, conv_for_task) = {
            let session = session_arc.lock().await;
            (
                session.mode_id.clone(),
                session.provider_key.clone(),
                session.working_dir.clone(),
                session.conversation.clone(),
            )
        };
        if current_mode == ACP_MODE_CODINGPLAN {
            let codingplan_ready = {
                let cfg = self.config.read().await;
                !cfg.providers.is_empty()
                    && !provider_key.trim().is_empty()
                    && cfg.providers.contains_key(&provider_key)
            };

            if !codingplan_ready {
                let chunk = acp::schema::ContentChunk::new(acp::schema::ContentBlock::Text(
                    acp::schema::TextContent::new(
                        "当前为 CodingPlan 模式，但尚未完成前置同步（账号/额度/模型）。请先触发一次 CodingPlan 同步（重新切换到 CodingPlan 或运行 /codingplan）；完成后即可在本模式下先计划再编码。",
                    ),
                ));
                self.send_update(
                    &sid_key,
                    acp::schema::SessionUpdate::AgentMessageChunk(chunk),
                )
                .await?;
                return Ok(acp::schema::PromptResponse::new(
                    acp::schema::StopReason::EndTurn,
                ));
            }
        }

        {
            let mut conv = conv_for_task.lock().await;
            conv.add_user_message(&user_text);
        }

        let prompt_result: acp::Result<acp::schema::StopReason> = async {
            let session_config = {
                let cfg_global = self.config.read().await;
                if cfg_global.providers.is_empty() {
                    return Err(acp::Error::invalid_params().data(
                        "no providers in config — run session/set_mode with modeId \"codingplan\" (same as /codingplan) or add [providers.*] to ~/.atomcode/config.toml",
                    ));
                }
                let mut cfg = cfg_global.clone();
                cfg.default_provider = provider_key;
                if cfg.default_provider.trim().is_empty() {
                    return Err(acp::Error::invalid_params().data(
                        "session has no provider selected — complete CodingPlan via session/set_mode (modeId \"codingplan\") or set the atomcode.provider session option",
                    ));
                }
                cfg
            };

            let provider_name = session_config.default_provider.clone();
            let provider_config = session_config
                .providers
                .get(&provider_name)
                .ok_or_else(|| {
                    acp::Error::new(
                        i32::from(acp::schema::ErrorCode::InvalidParams),
                        format!("provider '{provider_name}' is not configured"),
                    )
                })?
                .clone();
            let provider = provider::create_provider(&provider_config).map_err(acp::Error::from)?;
            let ctx = atomcode_core::ctx::for_provider(&provider_config);

            let cancel = CancellationToken::new();
            {
                let mut map = self.cancel_tokens.write().await;
                map.insert(sid_key.clone(), cancel.clone());
            }

            let tool_context = tool::ToolContext::new(working_dir.clone());
            let shared_tools = self.shared_tools.clone();

            let permission = Box::new(AutoPermissionDecider::new(AutoPermissionMode::BypassAll));
            let mut turn_runner = TurnRunner {
                provider: provider.into(),
                tools: shared_tools,
                context: tool_context,
                config: session_config.clone(),
                ctx,
                permission,
                recently_edited_files: Vec::new(),
                recent_calls: Vec::new(),
                file_read_counts: HashMap::new(),
            };

            let system_prompt = build_acp_system_prompt(&working_dir, &current_mode);
            let (turn_tx, mut turn_rx) = tokio::sync::mpsc::unbounded_channel::<TurnEvent>();

            let cancel_run = cancel.clone();
            let turn_task = tokio::task::spawn_local(async move {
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
                            let chunk = acp::schema::ContentChunk::new(
                                acp::schema::ContentBlock::Text(acp::schema::TextContent::new(
                                    text,
                                )),
                            );
                            self.send_update(
                                &sid_key,
                                acp::schema::SessionUpdate::AgentMessageChunk(chunk),
                            )
                            .await?;
                        }
                        TurnEvent::ToolCallStarted {
                            id,
                            name,
                            arguments,
                        } => {
                            let tool_id = acp::schema::ToolCallId::new(id);
                            let kind = acp_tool_kind(&name);
                            let locations = acp_tool_locations(&name, &arguments);
                            let title = name.to_string();
                            let mut tc = acp::schema::ToolCall::new(tool_id.clone(), title)
                                .kind(kind)
                                .locations(locations);
                            if let Ok(raw) = serde_json::from_str::<serde_json::Value>(&arguments) {
                                tc = tc.raw_input(raw);
                            }
                            self.send_update(&sid_key, acp::schema::SessionUpdate::ToolCall(tc))
                                .await?;
                            let fields = acp::schema::ToolCallUpdateFields::new()
                                .status(acp::schema::ToolCallStatus::InProgress)
                                .kind(kind)
                                .title(name)
                                .content(vec![acp::schema::ToolCallContent::from(arguments)]);
                            self.send_update(
                                &sid_key,
                                acp::schema::SessionUpdate::ToolCallUpdate(
                                    acp::schema::ToolCallUpdate::new(tool_id, fields),
                                ),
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
                            let tool_id = acp::schema::ToolCallId::new(call_id);
                            let kind = acp_tool_kind(&name);
                            let status = if success {
                                acp::schema::ToolCallStatus::Completed
                            } else {
                                acp::schema::ToolCallStatus::Failed
                            };
                            let mut fields = acp::schema::ToolCallUpdateFields::new()
                                .status(status)
                                .kind(kind)
                                .content(vec![acp::schema::ToolCallContent::from(output.clone())]);
                            fields = fields.raw_output(serde_json::Value::String(output));
                            self.send_update(
                                &sid_key,
                                acp::schema::SessionUpdate::ToolCallUpdate(
                                    acp::schema::ToolCallUpdate::new(tool_id, fields),
                                ),
                            )
                            .await?;
                        }
                        TurnEvent::TokenUsage { .. } => {}
                        TurnEvent::Error(e) => {
                            let chunk = acp::schema::ContentChunk::new(
                                acp::schema::ContentBlock::Text(acp::schema::TextContent::new(
                                    format!("[error] {e}"),
                                )),
                            );
                            self.send_update(
                                &sid_key,
                                acp::schema::SessionUpdate::AgentMessageChunk(chunk),
                            )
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

            if cancel.is_cancelled() || loop_result.is_err() {
                // The client has cancelled or the stream failed; stop the background turn task.
                turn_task.abort();
            }
            let turn_task_result = turn_task.await;

            let _ = self.cancel_tokens.write().await.remove(&sid_key);
            loop_result?;
            if let Err(e) = turn_task_result {
                if !e.is_cancelled() {
                    return Err(acp::Error::internal_error()
                        .data(format!("turn runner task join error: {e}")));
                }
            }

            if cancel.is_cancelled() {
                Ok(acp::schema::StopReason::Cancelled)
            } else {
                Ok(acp::schema::StopReason::EndTurn)
            }
        }
        .await;

        // Keep ACP in-memory and persisted session history aligned even when prompt fails mid-turn.
        self.persist_session_best_effort(&session_arc).await;

        prompt_result.map(acp::schema::PromptResponse::new)
    }

    async fn cancel(&self, args: acp::schema::CancelNotification) -> acp::Result<()> {
        let key = args.session_id.to_string();
        if let Some(t) = self.cancel_tokens.write().await.remove(&key) {
            t.cancel();
        }
        Ok(())
    }

    async fn load_session(
        &self,
        args: acp::schema::LoadSessionRequest,
    ) -> acp::Result<acp::schema::LoadSessionResponse> {
        let working_dir = Self::resolve_session_working_dir(&args.cwd)?;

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

        let (provider_key, mode_id, opts, models) = {
            let cfg = self.config.read().await;
            let pk = acp_resolve_session_provider_key(&cfg);
            let mode = acp_default_mode_id(&cfg).to_string();
            let o = acp_session_config_options(&cfg, &pk, &mode);
            let m = acp_session_models_state(&cfg, &pk);
            (pk, mode, o, m)
        };

        let inner = Arc::new(Mutex::new(AcpSession {
            working_dir,
            conversation: conversation.clone(),
            persist,
            provider_key: provider_key.clone(),
            mode_id: mode_id.clone(),
        }));

        let sid_key = args.session_id.to_string();
        let mut sessions = self.sessions.write().await;
        if sessions.contains_key(&sid_key) {
            return Err(acp::Error::invalid_params()
                .data("session is already active in this agent process"));
        }
        sessions.insert(sid_key.clone(), inner);
        drop(sessions);

        Ok(acp::schema::LoadSessionResponse::new()
            .modes(Some(acp_session_modes_state(&mode_id)))
            .models(models)
            .config_options(Some(opts)))
    }

    async fn set_session_mode(
        &self,
        args: acp::schema::SetSessionModeRequest,
    ) -> acp::Result<acp::schema::SetSessionModeResponse> {
        let sid = args.session_id.to_string();
        let mode_id = args.mode_id.to_string();

        let canonical = acp_canonical_mode_id(&mode_id).ok_or_else(|| {
            acp::Error::invalid_params().data(format!(
                "unknown mode_id '{mode_id}' — supported: \"{ACP_MODE_AGENT}\", \"{ACP_MODE_CODINGPLAN}\""
            ))
        })?;

        let session_arc = {
            let sessions = self.sessions.read().await;
            sessions
                .get(&sid)
                .cloned()
                .ok_or_else(|| acp::Error::invalid_params().data("unknown session"))?
        };
        {
            let mut session = session_arc.lock().await;
            session.mode_id = canonical.to_string();
        }

        match canonical {
            ACP_MODE_AGENT => {
                self.send_update(
                    &sid,
                    acp::schema::SessionUpdate::CurrentModeUpdate(
                        acp::schema::CurrentModeUpdate::new(ACP_MODE_AGENT),
                    ),
                )
                .await?;
                Ok(acp::schema::SetSessionModeResponse::new())
            }
            ACP_MODE_CODINGPLAN => {
                self.run_codingplan_mode(&sid).await?;
                Ok(acp::schema::SetSessionModeResponse::new())
            }
            _ => Err(acp::Error::internal_error().data("unsupported canonical mode state")),
        }
    }

    async fn set_session_model(
        &self,
        args: acp::schema::SetSessionModelRequest,
    ) -> acp::Result<acp::schema::SetSessionModelResponse> {
        let sid_key = args.session_id.to_string();
        let new_key = args.model_id.to_string();

        {
            let cfg = self.config.read().await;
            if !cfg.providers.contains_key(&new_key) {
                return Err(acp::Error::invalid_params().data(format!(
                    "unknown model/provider '{new_key}' — valid keys are listed in ~/.atomcode/config.toml [providers.*]"
                )));
            }
        }

        let session_arc = {
            let sessions = self.sessions.read().await;
            sessions
                .get(&sid_key)
                .cloned()
                .ok_or_else(|| acp::Error::invalid_params().data("unknown session"))?
        };

        let mode = {
            let mut s = session_arc.lock().await;
            s.provider_key = new_key.clone();
            s.mode_id.clone()
        };

        let opts = {
            let cfg = self.config.read().await;
            acp_session_config_options(&cfg, &new_key, &mode)
        };
        self.send_update(
            &sid_key,
            acp::schema::SessionUpdate::ConfigOptionUpdate(acp::schema::ConfigOptionUpdate::new(
                opts,
            )),
        )
        .await?;

        Ok(acp::schema::SetSessionModelResponse::new())
    }

    async fn reload_config_from_disk(&self) -> acp::Result<()> {
        let path = Config::default_path();
        let new_cfg = Config::load(&path).map_err(|e| {
            acp::Error::internal_error()
                .data(format!("reload config from {}: {e:#}", path.display()))
        })?;
        *self.config.write().await = new_cfg;
        Ok(())
    }

    async fn send_text_as_agent_chunks(&self, sid: &str, text: &str) -> acp::Result<()> {
        const MAX_CHARS: usize = 16_384;
        let mut iter = text.chars().peekable();
        while iter.peek().is_some() {
            let mut piece = String::new();
            while piece.chars().count() < MAX_CHARS {
                match iter.next() {
                    Some(c) => piece.push(c),
                    None => break,
                }
            }
            let chunk = acp::schema::ContentChunk::new(acp::schema::ContentBlock::Text(
                acp::schema::TextContent::new(piece),
            ));
            self.send_update(sid, acp::schema::SessionUpdate::AgentMessageChunk(chunk))
                .await?;
        }
        Ok(())
    }

    async fn run_codingplan_mode(&self, sid: &str) -> acp::Result<()> {
        let sync_lock = self.codingplan_lock_for_session(sid).await;
        let _sync_guard = sync_lock.lock().await;

        {
            let sessions = self.sessions.read().await;
            if !sessions.contains_key(sid) {
                return Err(acp::Error::invalid_params().data("unknown session"));
            }
        }

        // 幂等检查：如果 config 已有 providers 且 session 有有效的 provider_key，说明已初始化过，跳过
        let already_initialized = {
            let sessions = self.sessions.read().await;
            if let Some(s) = sessions.get(sid) {
                let session = s.lock().await;
                let cfg = self.config.read().await;
                !cfg.providers.is_empty()
                    && !session.provider_key.trim().is_empty()
                    && cfg.providers.contains_key(&session.provider_key)
            } else {
                false
            }
        };

        if already_initialized {
            self.send_update(
                sid,
                acp::schema::SessionUpdate::CurrentModeUpdate(
                    acp::schema::CurrentModeUpdate::new(ACP_MODE_CODINGPLAN),
                ),
            )
            .await?;
            let (provider_key, opts) = {
                let cfg = self.config.read().await;
                let pk = acp_resolve_session_provider_key(&cfg);
                let o = acp_session_config_options(&cfg, &pk, ACP_MODE_CODINGPLAN);
                (pk, o)
            };
            {
                let sessions = self.sessions.read().await;
                if let Some(s) = sessions.get(sid) {
                    let mut g = s.lock().await;
                    g.provider_key = provider_key;
                }
            }
            self.send_update(
                sid,
                acp::schema::SessionUpdate::ConfigOptionUpdate(acp::schema::ConfigOptionUpdate::new(opts)),
            )
            .await?;
            return Ok(());
        }

        self.send_update(
            sid,
            acp::schema::SessionUpdate::CurrentModeUpdate(acp::schema::CurrentModeUpdate::new(
                ACP_MODE_CODINGPLAN,
            )),
        )
        .await?;

        let report = tokio::task::spawn_blocking(atomcode_core::coding_plan::run_cli_sync_flow)
            .await
            .map_err(|e| acp::Error::internal_error().data(e.to_string()))?
            .map_err(|e| acp::Error::internal_error().data(format!("{e:#}")))?;

        self.reload_config_from_disk().await?;

        let (provider_key, opts) = {
            let cfg = self.config.read().await;
            let pk = acp_resolve_session_provider_key(&cfg);
            let o = acp_session_config_options(&cfg, &pk, ACP_MODE_CODINGPLAN);
            (pk, o)
        };

        {
            let sessions = self.sessions.read().await;
            if let Some(s) = sessions.get(sid) {
                let mut g = s.lock().await;
                g.provider_key = provider_key;
            }
        }

        self.send_text_as_agent_chunks(sid, &report).await?;

        self.send_update(
            sid,
            acp::schema::SessionUpdate::ConfigOptionUpdate(acp::schema::ConfigOptionUpdate::new(
                opts,
            )),
        )
        .await?;

        Ok(())
    }

    async fn set_session_config_option(
        &self,
        args: acp::schema::SetSessionConfigOptionRequest,
    ) -> acp::Result<acp::schema::SetSessionConfigOptionResponse> {
        let cfg_id = args.config_id.to_string();

        if cfg_id == ACP_MODE_CONFIG_ID {
            let sid = args.session_id.to_string();
            let mode_id = args.value.to_string();
            let canonical = acp_canonical_mode_id(&mode_id).ok_or_else(|| {
                acp::Error::invalid_params().data(format!(
                    "unknown mode '{mode_id}' for config option '{ACP_MODE_CONFIG_ID}'"
                ))
            })?;

            let session_arc = {
                let sessions = self.sessions.read().await;
                sessions
                    .get(&sid)
                    .cloned()
                    .ok_or_else(|| acp::Error::invalid_params().data("unknown session"))?
            };
            {
                let mut s = session_arc.lock().await;
                s.mode_id = canonical.to_string();
            }

            if canonical == ACP_MODE_CODINGPLAN {
                self.run_codingplan_mode(&sid).await?;
            } else {
                self.send_update(
                    &sid,
                    acp::schema::SessionUpdate::CurrentModeUpdate(
                        acp::schema::CurrentModeUpdate::new(ACP_MODE_AGENT),
                    ),
                )
                .await?;
            }

            let (provider_key, mode_id) = {
                let s = session_arc.lock().await;
                (s.provider_key.clone(), s.mode_id.clone())
            };
            let opts = {
                let cfg = self.config.read().await;
                acp_session_config_options(&cfg, &provider_key, &mode_id)
            };
            return Ok(acp::schema::SetSessionConfigOptionResponse::new(opts));
        }

        if cfg_id != ACP_PROVIDER_CONFIG_ID && cfg_id != ACP_MODEL_CONFIG_ID {
            return Err(acp::Error::invalid_params().data(format!(
                "unknown session config option id {}, expected one of: {}, {}, {}",
                args.config_id, ACP_PROVIDER_CONFIG_ID, ACP_MODEL_CONFIG_ID, ACP_MODE_CONFIG_ID
            )));
        }

        let new_key = args.value.to_string();
        {
            let cfg = self.config.read().await;
            if !cfg.providers.contains_key(&new_key) {
                return Err(acp::Error::invalid_params().data(format!(
                    "unknown provider '{new_key}' — valid keys are listed in ~/.atomcode/config.toml [providers.*]"
                )));
            }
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

        let mode = {
            let s = session_arc.lock().await;
            s.mode_id.clone()
        };
        let opts = {
            let cfg = self.config.read().await;
            acp_session_config_options(&cfg, &current, &mode)
        };
        Ok(acp::schema::SetSessionConfigOptionResponse::new(opts))
    }

    async fn close_session(
        &self,
        args: acp::schema::CloseSessionRequest,
    ) -> acp::Result<acp::schema::CloseSessionResponse> {
        let key = args.session_id.to_string();
        if let Some(t) = self.cancel_tokens.write().await.remove(&key) {
            t.cancel();
        }
        self.sessions.write().await.remove(&key);
        self.codingplan_sync_locks.write().await.remove(&key);
        Ok(acp::schema::CloseSessionResponse::new())
    }
}

fn build_acp_system_prompt(working_dir: &Path, mode_id: &str) -> String {
    let cwd = working_dir.to_string_lossy();
    let mode = acp_canonical_mode_id(mode_id).unwrap_or(ACP_MODE_AGENT);
    let mode_block = match mode {
        ACP_MODE_AGENT => {
            r#"## MODE: AGENT
- Primary goal: complete coding tasks by making concrete changes.
- Prefer implementing with tools over giving high-level instructions.
- Keep responses concise, action-oriented, and verifiable.
"#
        }
        ACP_MODE_CODINGPLAN => {
            r#"## MODE: CODINGPLAN
- Primary goal: use a plan-first coding workflow.
- Start with a concise execution plan, then implement step-by-step.
- If account/plan/model prerequisites are missing, finish setup/sync first.
"#
        }
        _ => unreachable!(),
    };
    format!(
        r#"You are AtomCode, an expert coding agent connected via the Agent Client Protocol (ACP).

## WORKING DIRECTORY
{cwd}

## CORE PRINCIPLES
1. Be concise and outcome-focused.
2. Use tools when needed; prefer reading before editing.
3. Follow the active ACP session mode strictly.

{mode_block}

## SESSION MODES (ACP)
The host switches modes with `session/set_mode`.
- `agent`: normal coding workflow (same role as TUI chat).
- `codingplan`: plan-first coding workflow; setup/sync runs as needed.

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
                acp::schema::SessionNotification,
                oneshot::Sender<acp::Result<()>>,
            )>();

            let agent = Arc::new(AtomCodeAcpAgent::new(
                notify_tx,
                Arc::new(RwLock::new(config)),
            ));
            let transport = ByteStreams::new(outgoing, incoming);

            let run = Agent
                .builder()
                .name("atomcode")
                .on_receive_request(
                    {
                        let agent = agent.clone();
                        async move |req: acp::schema::InitializeRequest, responder, _cx| {
                            responder.respond(agent.initialize(req).await?)
                        }
                    },
                    on_receive_request!(),
                )
                .on_receive_request(
                    {
                        let agent = agent.clone();
                        async move |req: acp::schema::AuthenticateRequest, responder, _cx| {
                            responder.respond(agent.authenticate(req).await?)
                        }
                    },
                    on_receive_request!(),
                )
                .on_receive_request(
                    {
                        let agent = agent.clone();
                        async move |req: acp::schema::NewSessionRequest, responder, _cx| {
                            responder.respond(agent.new_session(req).await?)
                        }
                    },
                    on_receive_request!(),
                )
                .on_receive_request(
                    {
                        let agent = agent.clone();
                        async move |req: acp::schema::PromptRequest, responder, _cx| {
                            responder.respond(agent.prompt(req).await?)
                        }
                    },
                    on_receive_request!(),
                )
                .on_receive_request(
                    {
                        let agent = agent.clone();
                        async move |req: acp::schema::LoadSessionRequest, responder, _cx| {
                            responder.respond(agent.load_session(req).await?)
                        }
                    },
                    on_receive_request!(),
                )
                .on_receive_request(
                    {
                        let agent = agent.clone();
                        async move |req: acp::schema::SetSessionModeRequest, responder, _cx| {
                            responder.respond(agent.set_session_mode(req).await?)
                        }
                    },
                    on_receive_request!(),
                )
                .on_receive_request(
                    {
                        let agent = agent.clone();
                        async move |req: acp::schema::SetSessionConfigOptionRequest,
                                    responder,
                                    _cx| {
                            responder.respond(agent.set_session_config_option(req).await?)
                        }
                    },
                    on_receive_request!(),
                )
                .on_receive_request(
                    {
                        let agent = agent.clone();
                        async move |req: acp::schema::SetSessionModelRequest, responder, _cx| {
                            responder.respond(agent.set_session_model(req).await?)
                        }
                    },
                    on_receive_request!(),
                )
                .on_receive_request(
                    {
                        let agent = agent.clone();
                        async move |req: acp::schema::CloseSessionRequest, responder, _cx| {
                            responder.respond(agent.close_session(req).await?)
                        }
                    },
                    on_receive_request!(),
                )
                .on_receive_notification(
                    {
                        let agent = agent.clone();
                        async move |notif: acp::schema::CancelNotification, _cx| {
                            agent.cancel(notif).await
                        }
                    },
                    on_receive_notification!(),
                )
                .on_receive_dispatch(
                    async move |msg: Dispatch, cx: ConnectionTo<Client>| {
                        msg.respond_with_error(acp::Error::method_not_found(), cx)
                    },
                    on_receive_dispatch!(),
                )
                .connect_with(transport, async move |cx: ConnectionTo<Client>| {
                    let cx_fwd = cx.clone();
                    tokio::task::spawn_local(async move {
                        while let Some((notification, done)) = notify_rx.recv().await {
                            if let Err(e) = cx_fwd.send_notification(notification) {
                                eprintln!("[atomcode acp] session_notification error: {e}");
                                let _ = done.send(Err(acp::Error::into_internal_error(
                                    std::io::Error::new(
                                        std::io::ErrorKind::BrokenPipe,
                                        format!("ACP session_notification send failed: {e}"),
                                    ),
                                )));
                                break;
                            }
                            let _ = done.send(Ok(()));
                        }
                    });

                    std::future::pending::<acp::Result<()>>().await
                })
                .await;

            run.map_err(|e| anyhow::anyhow!("{e}"))
        })
        .await
}

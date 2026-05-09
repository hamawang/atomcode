// API response types
export interface HealthResponse {
  status: string;
  version: string;
  service: string;
}

export interface ProjectInfo {
  hash: string;
  name: string;
  working_dir: string;
  description?: string;
  session_count: number;
  created_at: number;
  last_updated: number;
}

export interface ProjectState {
  working_dir: string;
  previous_dir?: string;
  recent_dirs: string[];
  name: string;
}

export interface ChangeDirRequest {
  path: string;
}

export interface ChangeDirResponse {
  success: boolean;
  message: string;
  current_dir: string;
  project_hash: string;
}

export interface SessionMeta {
  id: string;
  name: string;
  working_dir: string;
  created_at: number;
  updated_at: number;
  message_count: number;
  file_size?: number;
}

export interface SessionMetaWithProject {
  project_hash: string;
  meta: SessionMeta;
}

export interface CreateSessionRequest {
  working_dir?: string;
  title?: string;
}

export interface CreateSessionResponse {
  id: string;
  name: string;
  working_dir: string;
  project_hash: string;
  created_at: number;
}

export interface ArtifactInfo {
  id: string;
  artifact_type: string;
  title?: string;
  language?: string;
  content: string;
}

export interface ToolCallInfo {
  id: string;
  name: string;
  arguments: string;
  display: string;
}

export interface ToolResultInfo {
  success: boolean;
  summary: string;
  line_count: number;
}

export interface MessageInfo {
  role: string;
  content: string;
  tool_calls?: ToolCallInfo[];
  tool_result?: ToolResultInfo;
  artifacts?: ArtifactInfo[];
  reasoning_content?: string;
}

export interface SessionDetail {
  id: string;
  name: string;
  working_dir: string;
  created_at: number;
  updated_at: number;
  message_count: number;
  messages: MessageInfo[];
}

export interface RenameRequest {
  name: string;
}

export interface ModelInfo {
  provider: string;
  model: string;
  provider_type: string;
  is_default: boolean;
}

export interface ChatRequest {
  message: string;
  working_dir?: string;
  provider?: string;
  session_id?: string;
}

export interface ChatEvent {
  type: string;
  content?: string;
  name?: string;
  arguments?: string;
  output?: string;
  success?: boolean;
  duration_ms?: number;
  prompt?: number;
  completion?: number;
  total?: number;
  id?: string;
  artifact_type?: string;
  language?: string;
  title?: string;
  tokens?: number;
  tool_calls?: number;
  message?: string;
  // thinking/reasoning content
  reasoning?: string;
  session_id?: string;
}

// Config types
export interface ProviderConfigInfo {
  type: string;
  api_key?: string;
  model: string;
  base_url?: string;
  system_prompt?: string;
  user_agent?: string;
  context_window: number;
  max_tokens?: number;
}

export interface ConfigInfo {
  default_provider: string;
  providers: Record<string, ProviderConfigInfo>;
}
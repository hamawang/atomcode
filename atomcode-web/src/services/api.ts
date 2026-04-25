import axios from 'axios';
import type { HealthResponse, ProjectInfo, ProjectState, ChangeDirRequest, ChangeDirResponse, SessionMeta, SessionMetaWithProject, CreateSessionRequest, CreateSessionResponse, SessionDetail, ModelInfo, ChatRequest, ChatEvent, ConfigInfo } from '../types/api';

const API_BASE_URL = 'http://localhost:13456';

const apiClient = axios.create({
  baseURL: API_BASE_URL,
  headers: {
    'Content-Type': 'application/json',
  },
});

// Health check
export const healthCheck = async (): Promise<HealthResponse> => {
  const response = await apiClient.get('/health');
  return response.data;
};

// Get current project state
export const getProjectState = async (): Promise<ProjectState> => {
  const response = await apiClient.get('/project');
  return response.data;
};

// Change working directory
export const changeDirectory = async (request: ChangeDirRequest): Promise<ChangeDirResponse> => {
  const response = await apiClient.post('/cd', request);
  return response.data;
};

// List all projects
export const getProjects = async (): Promise<ProjectInfo[]> => {
  const response = await apiClient.get('/projects');
  return response.data;
};

// List sessions for a project
export const getProjectSessions = async (projectHash: string): Promise<SessionMeta[]> => {
  const response = await apiClient.get(`/projects/${projectHash}/sessions`);
  return response.data;
};

// Get session detail
export const getSessionDetail = async (projectHash: string, sessionId: string): Promise<SessionDetail> => {
  const response = await apiClient.get(`/projects/${projectHash}/sessions/${sessionId}`);
  return response.data;
};

// List all sessions across all projects
export const getAllSessions = async (): Promise<SessionMetaWithProject[]> => {
  const response = await apiClient.get('/sessions');
  return response.data;
};

// Create a new session
export const createSession = async (request: CreateSessionRequest): Promise<CreateSessionResponse> => {
  const response = await apiClient.post('/sessions', request);
  return response.data;
};

// Search sessions by name
export const searchSessions = async (keyword: string): Promise<SessionMetaWithProject[]> => {
  const response = await apiClient.get(`/sessions/search?q=${encodeURIComponent(keyword)}`);
  return response.data;
};

// Delete a session
export const deleteSession = async (projectHash: string, sessionId: string): Promise<string> => {
  const response = await apiClient.delete(`/projects/${projectHash}/sessions/${sessionId}`);
  return response.data;
};

// Rename a session
export const renameSession = async (projectHash: string, sessionId: string, name: string): Promise<string> => {
  const response = await apiClient.patch(`/projects/${projectHash}/sessions/${sessionId}/rename`, { name });
  return response.data;
};

// Get all available models
export const getModels = async (): Promise<ModelInfo[]> => {
  const response = await apiClient.get('/models');
  return response.data;
};

// Get configuration
export const getConfig = async (): Promise<ConfigInfo> => {
  const response = await apiClient.get('/config');
  return response.data;
};

// Update configuration
export const updateConfig = async (config: ConfigInfo): Promise<ConfigInfo> => {
  const response = await apiClient.put('/config', config);
  return response.data;
};

// Streaming chat API
export const streamChat = async (
  request: ChatRequest,
  onEvent: (event: ChatEvent) => void,
  onError: (error: Error) => void,
  onComplete: () => void
): Promise<() => void> => {
  const controller = new AbortController();
  
  console.log('[API] streamChat request:', request);

  try {
    const response = await fetch(`${API_BASE_URL}/chat`, {
      method: 'POST',
      headers: {
        'Content-Type': 'application/json',
      },
      body: JSON.stringify(request),
      signal: controller.signal,
    });

    console.log('[API] streamChat response status:', response.status);

    if (!response.ok) {
      const errorText = await response.text();
      console.error('[API] streamChat error response:', errorText);
      throw new Error(`HTTP error! status: ${response.status}: ${errorText}`);
    }

    const reader = response.body?.getReader();
    if (!reader) {
      throw new Error('No response body');
    }

    const decoder = new TextDecoder();
    let buffer = '';
    let eventCount = 0;

    const processStream = async () => {
      try {
        const { done, value } = await reader.read();
        
        if (done) {
          console.log(`[API] Stream done, received ${eventCount} events total`);
          onComplete();
          return;
        }

        const chunk = decoder.decode(value, { stream: true });
        console.log('[API] Raw chunk:', JSON.stringify(chunk));
        buffer += chunk;
        
        // Split buffer by double newlines (SSE event separator)
        // Also handle single newlines for compatibility
        const events = buffer.split(/\n\n|\r\n\r\n/);
        buffer = events.pop() || '';
        
        for (const eventBlock of events) {
          if (eventBlock.trim() === '') continue;
          
          // Parse each line in the event block
          const lines = eventBlock.split(/\n|\r\n/);
          for (const line of lines) {
            if (line.trim() === '') continue;
            
            // Handle SSE data line - support both "data: " and "data:" formats
            let data: string | null = null;
            if (line.startsWith('data: ')) {
              data = line.substring(6);
            } else if (line.startsWith('data:')) {
              data = line.substring(5);
              // Remove optional leading space
              if (data.startsWith(' ')) {
                data = data.substring(1);
              }
            }
            
            if (data !== null) {
              // Handle keep-alive ping
              if (data.trim() === 'ping') continue;
              
              try {
                const event: ChatEvent = JSON.parse(data);
                eventCount++;
                console.log('[API] SSE event #' + eventCount + ':', event.type, event);
                onEvent(event);
              } catch (error) {
                console.error('[API] Error parsing SSE data:', error, 'data:', data);
              }
            } else if (line.startsWith('event:')) {
              // SSE event type line, ignore - we use the type field in the JSON data
            } else if (line.startsWith('id:')) {
              // SSE event ID, ignore
            } else if (line.startsWith('retry:')) {
              // SSE retry directive, ignore
            } else if (line.trim()) {
              console.warn('[API] Unrecognized SSE line:', line);
            }
          }
        }

        processStream();
      } catch (err: any) {
        if (err.name === 'AbortError') {
          console.log('[API] Stream aborted by user');
          return;
        }
        console.error('[API] Stream read error:', err);
        onError(err);
      }
    };

    processStream();
  } catch (error: any) {
    if (error.name === 'AbortError') {
      console.log('[API] Request aborted by user');
      return () => {};
    }
    console.error('[API] streamChat error:', error);
    onError(error);
  }

  // Return a function to cancel the stream
  return () => controller.abort();
};

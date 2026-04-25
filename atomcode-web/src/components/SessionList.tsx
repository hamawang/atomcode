import { useState, useEffect } from 'react';
import type { SessionMetaWithProject, ProjectInfo } from '../types/api';
import { getAllSessions, createSession, searchSessions, deleteSession, getProjects } from '../services/api';

interface SessionListProps {
  onSessionSelect: (projectHash: string, sessionId: string) => void;
  activeSessionId?: string;
}

const SessionList: React.FC<SessionListProps> = ({ onSessionSelect, activeSessionId }) => {
  const [sessions, setSessions] = useState<SessionMetaWithProject[]>([]);
  const [searchTerm, setSearchTerm] = useState('');
  const [loading, setLoading] = useState(true);
  const [error, setError] = useState<string | null>(null);
  const [deleting, setDeleting] = useState<string | null>(null);

  // New session dialog state
  const [showNewDialog, setShowNewDialog] = useState(false);
  const [newWorkingDir, setNewWorkingDir] = useState('');
  const [newTitle, setNewTitle] = useState('');
  const [creating, setCreating] = useState(false);
  const [projects, setProjects] = useState<ProjectInfo[]>([]);

  useEffect(() => {
    loadSessions();
  }, []);

  const loadSessions = async () => {
    console.log('[SessionList] Loading sessions...');
    try {
      setLoading(true);
      setError(null);
      const data = await getAllSessions();
      console.log('[SessionList] Sessions loaded:', data.length);

      // Normalize data structure - handle both flat and nested formats
      const normalizedData = data.map((item: any) => {
        if (item.meta) return item;
        if (item.id && !item.meta) {
          return {
            project_hash: item.project_hash,
            meta: {
              id: item.id,
              name: item.name,
              working_dir: item.working_dir,
              created_at: item.created_at,
              updated_at: item.updated_at,
              message_count: item.message_count || 0,
              file_size: item.file_size || 0,
            }
          };
        }
        return item;
      });

      setSessions(normalizedData);
    } catch (err) {
      setError('Failed to load sessions');
      console.error('[SessionList] Load error:', err);
    } finally {
      setLoading(false);
    }
  };

  const loadProjects = async () => {
    try {
      const data = await getProjects();
      setProjects(data);
    } catch (err) {
      console.error('[SessionList] Load projects error:', err);
    }
  };

  const handleSearch = async (e: React.ChangeEvent<HTMLInputElement>) => {
    const term = e.target.value;
    setSearchTerm(term);

    if (term.trim() === '') {
      loadSessions();
      return;
    }

    try {
      setLoading(true);
      setError(null);
      const results = await searchSessions(term);
      setSessions(results);
    } catch (err) {
      setError('Failed to search sessions');
      console.error(err);
    } finally {
      setLoading(false);
    }
  };

  const handleOpenNewDialog = () => {
    setNewWorkingDir('');
    setNewTitle('');
    setShowNewDialog(true);
    loadProjects();
  };

  const handleCreateSession = async () => {
    console.log('[SessionList] Creating new session...');
    try {
      setCreating(true);
      setError(null);
      const request: { working_dir?: string; title?: string } = {};
      if (newWorkingDir.trim()) {
        request.working_dir = newWorkingDir.trim();
      }
      if (newTitle.trim()) {
        request.title = newTitle.trim();
      }
      const response = await createSession(request);
      console.log('[SessionList] Session created:', response);
      setShowNewDialog(false);
      await loadSessions();
      // Auto-navigate to the new session
      onSessionSelect(response.project_hash, response.id);
    } catch (err: any) {
      const errorMsg = err.response?.data || err.message || '创建会话失败';
      setError(`创建会话失败: ${errorMsg}`);
      console.error('[SessionList] Create session error:', err);
    } finally {
      setCreating(false);
    }
  };

  const handleDeleteSession = async (e: React.MouseEvent, projectHash: string, sessionId: string, sessionName: string) => {
    e.stopPropagation(); // Prevent session selection when clicking delete

    if (!window.confirm(`确定要删除 "${sessionName}" 吗？`)) {
      return;
    }

    console.log('[SessionList] Deleting session:', sessionId);
    setDeleting(sessionId);
    try {
      setError(null);
      await deleteSession(projectHash, sessionId);
      console.log('[SessionList] Session deleted:', sessionId);
      loadSessions();
    } catch (err: any) {
      const errorMsg = err.response?.data || err.message || '删除会话失败';
      setError(`删除会话失败: ${errorMsg}`);
      console.error('[SessionList] Delete session error:', err);
    } finally {
      setDeleting(null);
    }
  };

  const formatDate = (timestamp: number) => {
    const date = new Date(timestamp * 1000);
    return date.toLocaleString();
  };

  return (
    <div className="session-list">
      <div className="flex justify-between items-center mb-4">
        <h2 className="text-xl font-bold">会话</h2>
        <button
          onClick={handleOpenNewDialog}
          className="bg-primary hover:bg-primary/80 text-white px-3 py-1 rounded-md text-sm transition-colors"
        >
          新建会话
        </button>
      </div>

      <div className="mb-4">
        <input
          type="text"
          placeholder="搜索会话..."
          value={searchTerm}
          onChange={handleSearch}
          className="w-full bg-secondary/20 border border-secondary/40 rounded-lg p-2 focus:outline-none focus:ring-2 focus:ring-primary"
        />
      </div>

      {error && (
        <div className="error-message mb-4 flex items-start justify-between gap-2">
          <span>{error}</span>
          <button
            onClick={() => setError(null)}
            className="text-danger/70 hover:text-danger shrink-0 text-lg leading-none"
            title="关闭"
          >
            ✕
          </button>
        </div>
      )}

      {/* New Session Dialog */}
      {showNewDialog && (
        <div className="fixed inset-0 bg-black/60 flex items-center justify-center z-50" onClick={() => setShowNewDialog(false)}>
          <div className="bg-dark border border-secondary/50 rounded-xl p-6 w-[480px] max-h-[80vh] overflow-y-auto shadow-2xl" onClick={e => e.stopPropagation()}>
            <h3 className="text-lg font-bold mb-4">新建会话</h3>

            {/* Working directory input */}
            <div className="mb-4">
              <label className="block text-sm text-secondary mb-1">工程目录</label>
              <input
                type="text"
                placeholder="输入目录路径，如 /home/user/my-project"
                value={newWorkingDir}
                onChange={(e) => setNewWorkingDir(e.target.value)}
                className="w-full bg-secondary/20 border border-secondary/40 rounded-lg p-2 focus:outline-none focus:ring-2 focus:ring-primary"
              />
              <p className="text-xs text-secondary mt-1">留空则使用当前默认目录</p>
            </div>

            {/* Existing projects quick select */}
            {projects.length > 0 && (
              <div className="mb-4">
                <label className="block text-sm text-secondary mb-1">选择已有项目</label>
                <div className="max-h-40 overflow-y-auto space-y-1">
                  {projects.map((project) => (
                    <button
                      key={project.hash}
                      onClick={() => setNewWorkingDir(project.working_dir)}
                      className={`w-full text-left p-2 rounded-md text-sm transition-colors ${
                        newWorkingDir === project.working_dir
                          ? 'bg-primary/30 border border-primary/50'
                          : 'bg-secondary/10 hover:bg-secondary/20 border border-transparent'
                      }`}
                    >
                      <div className="font-medium truncate">{project.name}</div>
                      <div className="text-xs text-secondary truncate">{project.working_dir}</div>
                    </button>
                  ))}
                </div>
              </div>
            )}

            {/* Session title */}
            <div className="mb-6">
              <label className="block text-sm text-secondary mb-1">会话标题（可选）</label>
              <input
                type="text"
                placeholder="输入会话标题"
                value={newTitle}
                onChange={(e) => setNewTitle(e.target.value)}
                className="w-full bg-secondary/20 border border-secondary/40 rounded-lg p-2 focus:outline-none focus:ring-2 focus:ring-primary"
              />
            </div>

            {/* Actions */}
            <div className="flex justify-end gap-3">
              <button
                onClick={() => setShowNewDialog(false)}
                className="px-4 py-2 rounded-lg bg-secondary/20 hover:bg-secondary/30 transition-colors"
                disabled={creating}
              >
                取消
              </button>
              <button
                onClick={handleCreateSession}
                className="px-4 py-2 rounded-lg bg-primary hover:bg-primary/80 text-white transition-colors disabled:opacity-50"
                disabled={creating}
              >
                {creating ? (
                  <span className="flex items-center gap-2">
                    <span className="spinner"></span>
                    创建中...
                  </span>
                ) : '创建'}
              </button>
            </div>
          </div>
        </div>
      )}

      {loading ? (
        <div className="flex justify-center py-4">
          <div className="spinner"></div>
        </div>
      ) : sessions.length === 0 ? (
        <div className="text-center py-8 text-secondary">
          暂无会话，点击「新建会话」开始
        </div>
      ) : (
        <div className="space-y-2">
          {sessions.map((sessionWithProject) => {
            const meta = (sessionWithProject as any).meta || sessionWithProject;
            const sessionId = (meta as any).id;
            const sessionName = (meta as any).name || '未命名会话';
            const sessionUpdatedAt = (meta as any).updated_at || 0;
            const sessionWorkingDir = (meta as any).working_dir || '';

            if (!sessionId) {
              return null;
            }

            const isDeleting = deleting === sessionId;

            return (
              <div
                key={`${sessionWithProject.project_hash}-${sessionId}`}
                className={`session-item group ${activeSessionId === sessionId ? 'active' : ''}`}
                onClick={() => onSessionSelect(sessionWithProject.project_hash, sessionId)}
              >
                <div className="flex justify-between items-start">
                  <div className="flex-1 min-w-0">
                    <div className="font-medium truncate">{sessionName}</div>
                    <div className="text-xs text-secondary">
                      {formatDate(sessionUpdatedAt)}
                    </div>
                    <div className="text-xs text-secondary truncate">
                      {sessionWorkingDir}
                    </div>
                  </div>
                  <button
                    onClick={(e) => handleDeleteSession(e, sessionWithProject.project_hash, sessionId, sessionName)}
                    className="ml-2 opacity-0 group-hover:opacity-100 bg-danger/20 hover:bg-danger/40 text-danger px-2 py-1 rounded text-xs transition-opacity"
                    disabled={isDeleting}
                    title="删除会话"
                  >
                    {isDeleting ? '...' : '✕'}
                  </button>
                </div>
              </div>
            );
          })}
        </div>
      )}
    </div>
  );
};

export default SessionList;

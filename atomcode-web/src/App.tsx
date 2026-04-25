import { useState, useEffect } from 'react';
import SessionList from './components/SessionList';
import ChatInterface from './components/ChatInterface';
import ModelConfig from './components/ModelConfig';
import { healthCheck } from './services/api';

function App() {
  const [activeProjectHash, setActiveProjectHash] = useState<string>('');
  const [activeSessionId, setActiveSessionId] = useState<string>('');
  const [daemonStatus, setDaemonStatus] = useState<'online' | 'offline' | 'checking'>('checking');
  const [error, setError] = useState<string | null>(null);
  const [showOutline, setShowOutline] = useState(false);
  const [showConfig, setShowConfig] = useState(false);

  useEffect(() => {
    checkDaemonStatus();
    const interval = setInterval(checkDaemonStatus, 5000);
    return () => clearInterval(interval);
  }, []);

  const checkDaemonStatus = async () => {
    try {
      setError(null);
      await healthCheck();
      setDaemonStatus('online');
    } catch (err) {
      setDaemonStatus('offline');
      setError('AtomCode daemon is not running. Please start it with `atomcode-daemon`.');
      console.error(err);
    }
  };

  const handleSessionSelect = (projectHash: string, sessionId: string) => {
    setActiveProjectHash(projectHash);
    setActiveSessionId(sessionId);
  };

  return (
    <div className="flex h-screen overflow-hidden">
      <SessionList
        onSessionSelect={handleSessionSelect}
        activeSessionId={activeSessionId}
      />
      <div className="flex-1 flex flex-col min-w-0">
        <div className="bg-dark border-b border-secondary/50 px-3 py-1.5 flex justify-between items-center shrink-0">
          <div className="flex items-center">
            <h1 className="text-base font-bold">AtomCode</h1>
            <div className={`ml-2 ${daemonStatus === 'online' ? 'status-online' : 'status-offline'}`}></div>
            <span className={`ml-1 text-xs ${daemonStatus === 'online' ? 'text-success' : 'text-danger'}`}>
              {daemonStatus === 'checking' ? '...' : daemonStatus === 'online' ? 'Online' : 'Offline'}
            </span>
          </div>
          <div className="flex items-center gap-2 text-xs text-secondary">
            {activeSessionId ? (
              <>
                <span>Session: {activeSessionId}</span>
                <button
                  onClick={() => setShowOutline(!showOutline)}
                  className={`p-1 rounded transition-colors ${
                    showOutline ? 'bg-primary/20 text-primary' : 'bg-secondary/20 hover:bg-secondary/30 text-secondary'
                  }`}
                  title="对话大纲"
                >
                  ☰
                </button>
              </>
            ) : 'No session selected'}
            <button
              onClick={() => setShowConfig(true)}
              className="p-1 rounded bg-secondary/20 hover:bg-secondary/30 text-secondary transition-colors"
              title="模型配置"
            >
              ⚙
            </button>
          </div>
        </div>

        {error && (
          <div className="error-message m-4">
            {error}
          </div>
        )}

        {activeSessionId && activeProjectHash ? (
          <ChatInterface
            projectHash={activeProjectHash}
            sessionId={activeSessionId}
            showOutline={showOutline}
            onToggleOutline={() => setShowOutline(!showOutline)}
          />
        ) : (
          <div className="flex-1 flex items-center justify-center">
            <div className="text-center">
              <h2 className="text-xl font-bold mb-2">选择会话</h2>
              <p className="text-secondary">从左侧列表选择会话开始对话</p>
            </div>
          </div>
        )}
      </div>

      {showConfig && (
        <ModelConfig onClose={() => setShowConfig(false)} />
      )}
    </div>
  );
}

export default App;

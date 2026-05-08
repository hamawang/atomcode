import { useState, useEffect, useRef, useMemo } from 'react';
import ReactMarkdown from 'react-markdown';
import remarkGfm from 'remark-gfm';
import { Prism as SyntaxHighlighter } from 'react-syntax-highlighter';
import { coldarkDark } from 'react-syntax-highlighter/dist/esm/styles/prism';
import type { MessageInfo, ChatEvent } from '../types/api';
import { getSessionDetail, streamChat } from '../services/api';

interface ChatInterfaceProps {
  projectHash: string;
  sessionId: string;
  showOutline?: boolean;
  onToggleOutline?: () => void;
}

// Shared markdown components for ReactMarkdown
const markdownComponents = {
  code: ({ node, className, children, ref, ...props }: any) => {
    const match = /language-(\w+)/.exec(className || '');
    return className?.includes('language-') && match ? (
      <div className="code-block">
        <SyntaxHighlighter
          style={coldarkDark as any}
          language={match[1]}
          PreTag="div"
          {...props}
        >
          {String(children).replace(/\n$/, '')}
        </SyntaxHighlighter>
      </div>
    ) : (
      <code className="bg-gray-800/50 px-1 py-0.5 rounded text-sm" {...props}>
        {children}
      </code>
    );
  },
  table: ({ children, ...props }: any) => (
    <div className="overflow-x-auto my-2">
      <table className="markdown-table" {...props}>{children}</table>
    </div>
  ),
  th: ({ children, ...props }: any) => (
    <th className="markdown-th" {...props}>{children}</th>
  ),
  td: ({ children, ...props }: any) => (
    <td className="markdown-td" {...props}>{children}</td>
  ),
  h1: ({ children, ...props }: any) => (
    <h1 className="markdown-h1" {...props}>{children}</h1>
  ),
  h2: ({ children, ...props }: any) => (
    <h2 className="markdown-h2" {...props}>{children}</h2>
  ),
  h3: ({ children, ...props }: any) => (
    <h3 className="markdown-h3" {...props}>{children}</h3>
  ),
  h4: ({ children, ...props }: any) => (
    <h4 className="markdown-h4" {...props}>{children}</h4>
  ),
  ul: ({ children, ...props }: any) => (
    <ul className="markdown-ul" {...props}>{children}</ul>
  ),
  ol: ({ children, ...props }: any) => (
    <ol className="markdown-ol" {...props}>{children}</ol>
  ),
  li: ({ children, ...props }: any) => (
    <li className="markdown-li" {...props}>{children}</li>
  ),
  blockquote: ({ children, ...props }: any) => (
    <blockquote className="markdown-blockquote" {...props}>{children}</blockquote>
  ),
  hr: ({ ...props }: any) => (
    <hr className="markdown-hr" {...props} />
  ),
  p: ({ children, ...props }: any) => (
    <p className="markdown-p" {...props}>{children}</p>
  ),
  a: ({ children, href, ...props }: any) => (
    <a className="markdown-a" href={href} target="_blank" rel="noopener noreferrer" {...props}>{children}</a>
  ),
  strong: ({ children, ...props }: any) => (
    <strong className="markdown-strong" {...props}>{children}</strong>
  ),
  em: ({ children, ...props }: any) => (
    <em className="markdown-em" {...props}>{children}</em>
  ),
};

// Collapsible thinking block
const ThinkingBlock: React.FC<{ content: string }> = ({ content }) => {
  const [collapsed, setCollapsed] = useState(true);
  if (!content.trim()) return null;

  return (
    <div className="rounded-md text-xs my-1 bg-purple-900/15 border border-purple-800/30">
      <button
        onClick={() => setCollapsed(!collapsed)}
        className="w-full flex items-center justify-between p-2 hover:bg-purple-800/10 transition-colors"
      >
        <span className="flex items-center gap-1.5 text-purple-300/70">
          <span>💭</span>
          <span className="font-medium">思考过程</span>
        </span>
        <span className="text-secondary/50 text-[10px]">{collapsed ? '▶' : '▼'}</span>
      </button>
      {!collapsed && (
        <div className="px-2 pb-2 max-h-64 overflow-y-auto">
          <ReactMarkdown
            remarkPlugins={[remarkGfm]}
            components={markdownComponents}
          >
            {content}
          </ReactMarkdown>
        </div>
      )}
    </div>
  );
};

// Collapsible tool output block
const ToolOutputBlock: React.FC<{ label: string; content: string; success?: boolean; defaultCollapsed?: boolean }> = ({
  label, content, success, defaultCollapsed = true
}) => {
  const [collapsed, setCollapsed] = useState(defaultCollapsed);
  const lines = content.split('\n');
  const isLong = lines.length > 8 || content.length > 500;

  return (
    <div className={`rounded-md text-xs my-1 ${success === false ? 'bg-red-900/20 border border-red-900/30' : 'bg-gray-800/50 border border-gray-700/30'}`}>
      <button
        onClick={() => setCollapsed(!collapsed)}
        className="w-full flex items-center justify-between p-2 hover:bg-white/5 transition-colors"
      >
        <span className="flex items-center gap-1.5">
          {success === false ? (
            <span className="text-danger">✗</span>
          ) : success === true ? (
            <span className="text-success">✓</span>
          ) : null}
          <span className="text-secondary font-medium">{label}</span>
          {isLong && <span className="text-secondary/50">({lines.length}行)</span>}
        </span>
        <span className="text-secondary/50 text-[10px]">{collapsed ? '▶' : '▼'}</span>
      </button>
      {!collapsed && (
        <pre className="px-2 pb-2 overflow-x-auto text-secondary/80 whitespace-pre-wrap break-all max-h-64 overflow-y-auto">
          {isLong ? lines.slice(0, 200).join('\n') + (lines.length > 200 ? '\n... (截断)' : '') : content}
        </pre>
      )}
    </div>
  );
};

const ChatInterface: React.FC<ChatInterfaceProps> = ({ projectHash, sessionId, showOutline = false, onToggleOutline }) => {
  const [messages, setMessages] = useState<MessageInfo[]>([]);
  const [input, setInput] = useState('');
  const [loading, setLoading] = useState(true);
  const [sending, setSending] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [streaming, setStreaming] = useState(false);
  const [streamMessage, setStreamMessage] = useState('');
  const [currentToolCall, setCurrentToolCall] = useState<{ name: string; arguments: string } | null>(null);
  const [currentToolResult, setCurrentToolResult] = useState<{ output: string; success: boolean } | null>(null);
  const [streamThinking, setStreamThinking] = useState('');
  const hasErrorRef = useRef(false);
  const streamContentRef = useRef('');
  const streamThinkingRef = useRef('');
  const chatEndRef = useRef<HTMLDivElement>(null);
  const chatScrollRef = useRef<HTMLDivElement>(null);
  const cancelStreamRef = useRef<(() => void) | null>(null);
  const workingDirRef = useRef<string>('');
  const messageRefs = useRef<Map<number, HTMLDivElement>>(new Map());

  useEffect(() => {
    loadSession();
  }, [projectHash, sessionId]);

  useEffect(() => {
    scrollToBottom();
  }, [messages, streamMessage, currentToolCall, currentToolResult]);

  const loadSession = async (options?: { clearError?: boolean; showLoading?: boolean }) => {
    const clearError = options?.clearError !== false;
    const showLoading = options?.showLoading !== false;
    try {
      if (showLoading) setLoading(true);
      if (clearError) setError(null);
      console.log('[ChatInterface] Loading session:', projectHash, sessionId);
      const session = await getSessionDetail(projectHash, sessionId);
      console.log('[ChatInterface] Session loaded, messages:', session.messages?.length || 0);
      setMessages(session.messages || []);
      workingDirRef.current = session.working_dir || '';
    } catch (err: any) {
      console.error('[ChatInterface] Failed to load session:', err);
      const msg = err.response?.data || err.message || 'Unknown error';
      setError(`无法加载会话: ${msg}`);
    } finally {
      if (showLoading) setLoading(false);
    }
  };

  const scrollToBottom = () => {
    const container = chatScrollRef.current;
    if (container) {
      container.scrollTo({ top: container.scrollHeight, behavior: 'smooth' });
    }
  };

  const scrollToMessage = (index: number) => {
    const el = messageRefs.current.get(index);
    const container = chatScrollRef.current;
    if (el && container) {
      const containerRect = container.getBoundingClientRect();
      const elRect = el.getBoundingClientRect();
      // Calculate the scroll offset so the target element appears near the top of the container
      const offset = elRect.top - containerRect.top + container.scrollTop - 20;
      container.scrollTo({ top: offset, behavior: 'smooth' });
    }
  };

  // Build outline: extract user/assistant messages as navigation items
  const outline = useMemo(() => {
    const items: { index: number; role: string; summary: string }[] = [];
    for (let i = 0; i < messages.length; i++) {
      const msg = messages[i];
      if (msg.role === 'user' || msg.role === 'assistant') {
        const firstLine = msg.content.split('\n')[0] || '';
        const summary = firstLine.length > 60 ? firstLine.slice(0, 60) + '...' : firstLine;
        items.push({ index: i, role: msg.role, summary: summary || (msg.role === 'user' ? '提问' : '回复') });
      }
    }
    return items;
  }, [messages]);

  const handleSend = async () => {
    if (!input.trim() || sending) return;

    const userMessage = input.trim();

    setMessages(prev => [...prev, { role: 'user', content: userMessage }]);
    setInput('');
    setSending(true);
    setStreaming(true);
    setStreamMessage('');
    streamContentRef.current = '';
    setStreamThinking('');
    streamThinkingRef.current = '';
    setCurrentToolCall(null);
    setCurrentToolResult(null);
    setError(null);
    hasErrorRef.current = false;

    console.log('[ChatInterface] Sending message:', userMessage);

    try {
      const cancelStream = await streamChat(
        {
          message: userMessage,
          session_id: sessionId,
          working_dir: workingDirRef.current || undefined,
        },
        (event: ChatEvent) => {
          handleChatEvent(event);
        },
        (error: Error) => {
          console.error('[ChatInterface] Stream error:', error);
          setError(`连接错误: ${error.message}`);
          setSending(false);
          setStreaming(false);
        },
        () => {
          console.log('[ChatInterface] Stream completed');
          setSending(false);
          setStreaming(false);
          const content = streamContentRef.current;
          const thinkingContent = streamThinkingRef.current;
          if (content) {
            setMessages(msgs => [...msgs, {
              role: 'assistant',
              content,
              reasoning_content: thinkingContent || undefined,
            }]);
          }
          setStreamMessage('');
          streamContentRef.current = '';
          setStreamThinking('');
          streamThinkingRef.current = '';
          setCurrentToolCall(null);
          setCurrentToolResult(null);
          hasErrorRef.current = false;
        }
      );

      cancelStreamRef.current = cancelStream;
    } catch (err: any) {
      console.error('[ChatInterface] Failed to send message:', err);
      const msg = err.response?.data || err.message || '未知错误';
      setError(`发送失败: ${msg}`);
      setSending(false);
      setStreaming(false);
    }
  };

  const handleChatEvent = (event: ChatEvent) => {
    console.log('[ChatInterface] Chat event:', event.type, event);
    switch (event.type) {
      case 'text':
        const chunk = event.content || '';
        setStreamMessage(prev => prev + chunk);
        streamContentRef.current += chunk;
        break;
      case 'reasoning':
        const thinkingChunk = event.content || event.reasoning || '';
        streamThinkingRef.current += thinkingChunk;
        setStreamThinking(prev => prev + thinkingChunk);
        break;
      case 'tool_start':
        setCurrentToolCall({
          name: event.name || '',
          arguments: event.arguments || '',
        });
        setCurrentToolResult(null);
        break;
      case 'tool_result':
        setCurrentToolResult({
          output: event.output || '',
          success: event.success || false,
        });
        break;
      case 'tokens':
        console.log('[ChatInterface] Token usage:', event);
        break;
      case 'done':
        console.log('[ChatInterface] Done:', event);
        break;
      case 'error':
        const errMsg = event.message || '未知错误';
        setError(errMsg);
        hasErrorRef.current = true;
        break;
      case 'stopped':
        console.log('[ChatInterface] Chat was stopped');
        break;
      case 'artifact_start':
        console.log('[ChatInterface] Artifact started:', event);
        break;
      case 'artifact_content':
        console.log('[ChatInterface] Artifact content:', event);
        break;
      case 'artifact_end':
        console.log('[ChatInterface] Artifact ended:', event);
        break;
      default:
        console.log('[ChatInterface] Unknown event type:', event.type);
        break;
    }
  };

  const handleCancelStream = () => {
    if (cancelStreamRef.current) {
      cancelStreamRef.current();
      setSending(false);
      setStreaming(false);
      setStreamMessage('');
      setCurrentToolCall(null);
      setCurrentToolResult(null);
    }
  };

  const handleKeyDown = (e: React.KeyboardEvent) => {
    if (e.key === 'Enter' && !e.shiftKey) {
      e.preventDefault();
      handleSend();
    }
  };

  // Group messages: consecutive tool messages after an assistant message are grouped together
  const groupedMessages = useMemo(() => {
    const groups: { type: 'user' | 'assistant'; indices: number[]; assistantIndex: number }[] = [];
    let i = 0;
    while (i < messages.length) {
      if (messages[i].role === 'user') {
        groups.push({ type: 'user', indices: [i], assistantIndex: i });
        i++;
      } else if (messages[i].role === 'assistant') {
        const group: typeof groups[0] = { type: 'assistant', indices: [i], assistantIndex: i };
        i++;
        // Collect following tool messages into this group
        while (i < messages.length && messages[i].role === 'tool') {
          group.indices.push(i);
          i++;
        }
        groups.push(group);
      } else {
        // tool message without preceding assistant — skip or add standalone
        groups.push({ type: 'assistant', indices: [i], assistantIndex: i });
        i++;
      }
    }
    return groups;
  }, [messages]);

  const renderToolCall = (toolCall: { name: string; display: string; arguments: string }, idx: number) => {
    // Parse arguments to extract the actual command/content
    let displayText = toolCall.display || toolCall.arguments || '';
    // Truncate very long arguments for the summary line
    const maxLen = 120;
    const shortDisplay = displayText.length > maxLen ? displayText.slice(0, maxLen) + '...' : displayText;

    return (
      <ToolOutputBlock key={`tc-${idx}`} label={`🔧 ${toolCall.name}: ${shortDisplay}`} content={displayText} />
    );
  };

  const renderToolResult = (result: { success: boolean; summary: string; line_count: number }, idx: number) => {
    return (
      <div key={`tr-${idx}`} className="flex items-center gap-1.5 text-xs px-2 py-0.5">
        {result.success ? (
          <span className="text-success">✓</span>
        ) : (
          <span className="text-danger">✗</span>
        )}
        <span className="text-secondary/70 truncate">{result.summary}</span>
      </div>
    );
  };

  const renderMessageGroup = (group: typeof groupedMessages[0], groupIdx: number) => {
    if (group.type === 'user') {
      const msg = messages[group.indices[0]];
      return (
        <div
          key={groupIdx}
          ref={(el) => { if (el) messageRefs.current.set(group.assistantIndex, el); }}
          className="message user-message"
        >
          <div className="font-medium mb-1 text-sm">你</div>
          <div>{msg.content}</div>
        </div>
      );
    }

    // Assistant + tool messages group
    const assistantMsg = messages[group.indices[0]];
    const toolMessages = group.indices.slice(1).map(idx => messages[idx]);

    return (
      <div
        key={groupIdx}
        ref={(el) => { if (el) messageRefs.current.set(group.assistantIndex, el); }}
        className="message assistant-message"
      >
        <div className="font-medium mb-1 text-sm">AtomCode</div>

        {/* Thinking/reasoning content */}
        {assistantMsg.reasoning_content && (
          <ThinkingBlock content={assistantMsg.reasoning_content} />
        )}

        {/* Assistant text content */}
        {assistantMsg.content && (
          <ReactMarkdown remarkPlugins={[remarkGfm]} components={markdownComponents}>
            {assistantMsg.content}
          </ReactMarkdown>
        )}

        {/* Tool calls from assistant message */}
        {assistantMsg.tool_calls && assistantMsg.tool_calls.map((tc, idx) => renderToolCall(tc, idx))}

        {/* Tool result from assistant message */}
        {assistantMsg.tool_result && renderToolResult(assistantMsg.tool_result, 0)}

        {/* Subsequent tool messages */}
        {toolMessages.map((toolMsg, idx) => (
          <div key={`tool-${idx}`} className="mt-2">
            {toolMsg.tool_calls && toolMsg.tool_calls.map((tc, tcIdx) => renderToolCall(tc, tcIdx))}
            {toolMsg.tool_result && renderToolResult(toolMsg.tool_result, idx)}
            {/* If tool message has raw content, show it as collapsible output */}
            {toolMsg.content && !toolMsg.tool_calls?.length && !toolMsg.tool_result && (
              <ToolOutputBlock
                label="输出"
                content={toolMsg.content}
                success={undefined}
              />
            )}
          </div>
        ))}
      </div>
    );
  };

  return (
    <div className="flex h-full min-h-0">
      {/* Chat area */}
      <div className="flex flex-col flex-1 min-w-0">
        <div className="flex-1 overflow-y-auto p-4" ref={chatScrollRef}>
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

          {loading ? (
            <div className="flex justify-center py-8">
              <div className="spinner"></div>
            </div>
          ) : (
            <div className="flex flex-col space-y-4">
              {groupedMessages.map((group, idx) => renderMessageGroup(group, idx))}

              {streaming && (
                <div className="message assistant-message">
                  <div className="font-medium mb-1 text-sm">AtomCode</div>
                  {streamThinking && (
                    <ThinkingBlock content={streamThinking} />
                  )}
                  {streamMessage && (
                    <ReactMarkdown remarkPlugins={[remarkGfm]} components={markdownComponents}>
                      {streamMessage}
                    </ReactMarkdown>
                  )}
                  {!streamMessage && !currentToolCall && (
                    <div className="text-secondary text-sm">思考中...</div>
                  )}
                  {currentToolCall && (
                    <ToolOutputBlock
                      label={`🔧 ${currentToolCall.name}`}
                      content={currentToolCall.arguments}
                      defaultCollapsed={currentToolCall.arguments.length > 200}
                    />
                  )}
                  {currentToolResult && (
                    <div className="flex items-center gap-1.5 text-xs mt-1 px-2 py-0.5">
                      {currentToolResult.success ? (
                        <span className="text-success">✓</span>
                      ) : (
                        <span className="text-danger">✗</span>
                      )}
                      <span className="text-secondary/70 truncate max-w-md">{currentToolResult.output}</span>
                    </div>
                  )}
                </div>
              )}

              <div ref={chatEndRef} />
            </div>
          )}
        </div>

        <div className="input-area">
          <textarea
            value={input}
            onChange={(e) => setInput(e.target.value)}
            onKeyDown={handleKeyDown}
            placeholder="输入消息... (Enter 发送, Shift+Enter 换行)"
            className="input-field"
            disabled={sending}
            rows={2}
          />
          {streaming ? (
            <button
              onClick={handleCancelStream}
              className="bg-danger hover:bg-danger/80 text-white p-3 rounded-lg transition-colors"
            >
              取消
            </button>
          ) : (
            <button
              onClick={handleSend}
              className="send-button"
              disabled={!input.trim() || sending}
            >
              {sending ? (
                <div className="spinner"></div>
              ) : (
                '发送'
              )}
            </button>
          )}
        </div>
      </div>

      {/* Message outline panel */}
      {showOutline && (
        <div className="message-outline">
          <div className="flex justify-between items-center mb-3">
            <h3 className="text-xs font-bold text-secondary uppercase tracking-wider">对话大纲</h3>
            <button
              onClick={onToggleOutline}
              className="text-secondary/60 hover:text-secondary text-xs transition-colors"
            >
              ✕
            </button>
          </div>
          {outline.length === 0 ? (
            <div className="text-xs text-secondary/60 text-center py-4">暂无消息</div>
          ) : (
            <div className="space-y-0.5">
              {outline.map((item) => (
                <button
                  key={item.index}
                  onClick={() => scrollToMessage(item.index)}
                  className={`w-full text-left p-1.5 rounded text-xs transition-colors ${
                    item.role === 'user'
                      ? 'hover:bg-primary/10 border-l-2 border-primary/40'
                      : 'hover:bg-secondary/15 border-l-2 border-secondary/30'
                  }`}
                >
                  <div className="flex items-center gap-1 mb-0.5">
                    <span className={`text-[10px] font-medium ${item.role === 'user' ? 'text-primary/70' : 'text-secondary/60'}`}>
                      {item.role === 'user' ? '👤' : '🤖'}
                    </span>
                  </div>
                  <div className="text-secondary/80 truncate leading-tight">{item.summary}</div>
                </button>
              ))}
            </div>
          )}
        </div>
      )}
    </div>
  );
};

export default ChatInterface;

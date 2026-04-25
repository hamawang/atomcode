import { useState, useEffect } from 'react';
import type { ConfigInfo, ProviderConfigInfo } from '../types/api';
import { getConfig, updateConfig } from '../services/api';

interface ModelConfigProps {
  onClose: () => void;
}

const PROVIDER_TYPES = ['openai', 'claude', 'ollama', 'gemini'];

const defaultProvider = (): ProviderConfigInfo => ({
  type: 'openai',
  model: '',
  context_window: 128000,
});

const ModelConfig: React.FC<ModelConfigProps> = ({ onClose }) => {
  const [config, setConfig] = useState<ConfigInfo | null>(null);
  const [loading, setLoading] = useState(true);
  const [saving, setSaving] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [success, setSuccess] = useState(false);

  useEffect(() => {
    loadConfig();
  }, []);

  const loadConfig = async () => {
    try {
      setLoading(true);
      const cfg = await getConfig();
      setConfig(cfg);
    } catch (err: any) {
      setError(err.message || '加载配置失败');
    } finally {
      setLoading(false);
    }
  };

  const handleSave = async () => {
    if (!config) return;
    try {
      setSaving(true);
      setError(null);
      setSuccess(false);
      const result = await updateConfig(config);
      setConfig(result);
      setSuccess(true);
      setTimeout(() => setSuccess(false), 2000);
    } catch (err: any) {
      setError(err.response?.data || err.message || '保存配置失败');
    } finally {
      setSaving(false);
    }
  };

  const updateProvider = (name: string, field: keyof ProviderConfigInfo, value: string | number) => {
    if (!config) return;
    setConfig({
      ...config,
      providers: {
        ...config.providers,
        [name]: { ...config.providers[name], [field]: value || undefined },
      },
    });
  };

  const addProvider = () => {
    if (!config) return;
    const name = `provider_${Object.keys(config.providers).length + 1}`;
    setConfig({
      ...config,
      providers: { ...config.providers, [name]: defaultProvider() },
    });
  };

  const removeProvider = (name: string) => {
    if (!config) return;
    const { [name]: _, ...rest } = config.providers;
    const newDefault = config.default_provider === name
      ? Object.keys(rest)[0] || ''
      : config.default_provider;
    setConfig({ ...config, providers: rest, default_provider: newDefault });
  };

  if (loading) {
    return (
      <div className="fixed inset-0 bg-black/60 flex items-center justify-center z-50">
        <div className="bg-gray-900 rounded-lg p-6 w-[640px] max-h-[80vh] overflow-y-auto">
          <div className="flex justify-center py-8"><div className="spinner"></div></div>
        </div>
      </div>
    );
  }

  if (!config) return null;

  return (
    <div className="fixed inset-0 bg-black/60 flex items-center justify-center z-50" onClick={onClose}>
      <div className="bg-gray-900 rounded-lg p-5 w-[640px] max-h-[80vh] overflow-y-auto border border-gray-700" onClick={e => e.stopPropagation()}>
        {/* Header */}
        <div className="flex justify-between items-center mb-4">
          <h2 className="text-lg font-bold">模型配置</h2>
          <button onClick={onClose} className="text-secondary/60 hover:text-secondary text-xl leading-none">✕</button>
        </div>

        {error && (
          <div className="error-message mb-3 text-sm">{error}</div>
        )}
        {success && (
          <div className="bg-success/20 text-success p-2 rounded-md mb-3 text-sm">配置已保存</div>
        )}

        {/* Default provider */}
        <div className="mb-4">
          <label className="block text-xs font-medium text-secondary mb-1">默认模型</label>
          <select
            value={config.default_provider}
            onChange={e => setConfig({ ...config, default_provider: e.target.value })}
            className="w-full bg-secondary/20 border border-secondary/40 rounded-md p-2 text-sm focus:outline-none focus:ring-2 focus:ring-primary"
          >
            {Object.keys(config.providers).map(name => (
              <option key={name} value={name}>{name} ({config.providers[name].model})</option>
            ))}
          </select>
        </div>

        {/* Providers list */}
        <div className="space-y-4">
          {Object.entries(config.providers).map(([name, provider]) => (
            <div key={name} className="bg-gray-800/50 border border-gray-700/50 rounded-md p-3">
              <div className="flex justify-between items-center mb-2">
                <input
                  value={name}
                  onChange={e => {
                    if (!config) return;
                    const newProviders = { ...config.providers };
                    const oldProvider = newProviders[name];
                    delete newProviders[name];
                    newProviders[e.target.value] = oldProvider;
                    const newDefault = config.default_provider === name ? e.target.value : config.default_provider;
                    setConfig({ ...config, providers: newProviders, default_provider: newDefault });
                  }}
                  className="bg-transparent font-bold text-sm border-b border-transparent hover:border-secondary/50 focus:border-primary focus:outline-none px-1"
                />
                <button
                  onClick={() => removeProvider(name)}
                  className="text-danger/60 hover:text-danger text-xs"
                  title="删除"
                >
                  删除
                </button>
              </div>
              <div className="grid grid-cols-2 gap-2">
                <div>
                  <label className="block text-[10px] text-secondary/60 mb-0.5">类型</label>
                  <select
                    value={provider.type}
                    onChange={e => updateProvider(name, 'type', e.target.value)}
                    className="w-full bg-secondary/20 border border-secondary/30 rounded px-2 py-1 text-xs focus:outline-none focus:ring-1 focus:ring-primary"
                  >
                    {PROVIDER_TYPES.map(t => <option key={t} value={t}>{t}</option>)}
                  </select>
                </div>
                <div>
                  <label className="block text-[10px] text-secondary/60 mb-0.5">模型</label>
                  <input
                    value={provider.model}
                    onChange={e => updateProvider(name, 'model', e.target.value)}
                    className="w-full bg-secondary/20 border border-secondary/30 rounded px-2 py-1 text-xs focus:outline-none focus:ring-1 focus:ring-primary"
                    placeholder="gpt-4o / claude-opus-4 / ..."
                  />
                </div>
                <div>
                  <label className="block text-[10px] text-secondary/60 mb-0.5">API Key</label>
                  <input
                    type="password"
                    value={provider.api_key || ''}
                    onChange={e => updateProvider(name, 'api_key', e.target.value)}
                    className="w-full bg-secondary/20 border border-secondary/30 rounded px-2 py-1 text-xs focus:outline-none focus:ring-1 focus:ring-primary"
                    placeholder="sk-..."
                  />
                </div>
                <div>
                  <label className="block text-[10px] text-secondary/60 mb-0.5">Base URL</label>
                  <input
                    value={provider.base_url || ''}
                    onChange={e => updateProvider(name, 'base_url', e.target.value)}
                    className="w-full bg-secondary/20 border border-secondary/30 rounded px-2 py-1 text-xs focus:outline-none focus:ring-1 focus:ring-primary"
                    placeholder="https://api.openai.com/v1"
                  />
                </div>
                <div>
                  <label className="block text-[10px] text-secondary/60 mb-0.5">Context Window</label>
                  <input
                    type="number"
                    value={provider.context_window}
                    onChange={e => updateProvider(name, 'context_window', parseInt(e.target.value) || 128000)}
                    className="w-full bg-secondary/20 border border-secondary/30 rounded px-2 py-1 text-xs focus:outline-none focus:ring-1 focus:ring-primary"
                  />
                </div>
                <div>
                  <label className="block text-[10px] text-secondary/60 mb-0.5">Max Tokens</label>
                  <input
                    type="number"
                    value={provider.max_tokens || ''}
                    onChange={e => updateProvider(name, 'max_tokens', e.target.value ? parseInt(e.target.value) : '')}
                    className="w-full bg-secondary/20 border border-secondary/30 rounded px-2 py-1 text-xs focus:outline-none focus:ring-1 focus:ring-primary"
                    placeholder="自动"
                  />
                </div>
              </div>
            </div>
          ))}
        </div>

        {/* Actions */}
        <div className="flex justify-between items-center mt-4 pt-3 border-t border-secondary/30">
          <button
            onClick={addProvider}
            className="text-xs text-primary hover:text-primary/80 transition-colors"
          >
            + 添加模型
          </button>
          <div className="flex gap-2">
            <button
              onClick={onClose}
              className="px-3 py-1.5 text-xs rounded-md bg-secondary/20 hover:bg-secondary/30 transition-colors"
            >
              取消
            </button>
            <button
              onClick={handleSave}
              disabled={saving}
              className="px-4 py-1.5 text-xs rounded-md bg-primary hover:bg-primary/80 text-white transition-colors disabled:opacity-50"
            >
              {saving ? '保存中...' : '保存配置'}
            </button>
          </div>
        </div>
      </div>
    </div>
  );
};

export default ModelConfig;

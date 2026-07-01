// Rename + delete + export dialogs for a session (triggered from the sidebar item menu).

import { useEffect, useRef, useState } from 'preact/hooks';
import {
  renameSession,
  deleteSession,
  exportSessionAsMarkdown,
  SessionMetaWithProject,
} from '../api';
import { useT } from '../settings';

interface RenameDialogProps {
  session: SessionMetaWithProject;
  onClose: () => void;
  /** Called with the new name after a successful rename. */
  onDone: (name: string) => void;
}

export function RenameDialog({ session, onClose, onDone }: RenameDialogProps) {
  const t = useT();
  const [name, setName] = useState(session.name || '');
  const [busy, setBusy] = useState(false);
  const inputRef = useRef<HTMLInputElement>(null);

  useEffect(() => {
    inputRef.current?.focus();
    inputRef.current?.select();
  }, []);

  async function submit() {
    const n = name.trim();
    if (!n || busy) return;
    setBusy(true);
    try {
      await renameSession(session.project_hash, session.id, n);
      onDone(n);
      onClose();
    } catch {
      setBusy(false);
    }
  }

  return (
    <div
      class="modal-overlay"
      onClick={(e) => {
        if (e.target === e.currentTarget) onClose();
      }}
    >
      <div class="modal-card modal-card-sm">
        <div class="modal-header">
          <span>✎</span>
          <h3>{t('rename.title')}</h3>
          <button class="ghost-btn modal-close" onClick={onClose} aria-label={t('common.cancel')}>
            ×
          </button>
        </div>
        <div class="modal-body">
          <input
            ref={inputRef}
            class="menu-input"
            type="text"
            value={name}
            placeholder={t('rename.placeholder')}
            onInput={(e) => setName((e.target as HTMLInputElement).value)}
            onKeyDown={(e) => {
              // 忽略输入法组字阶段的回车（选词确认），避免误触发保存。
              if (e.isComposing) return;
              if (e.key === 'Enter') submit();
            }}
          />
        </div>
        <div class="modal-footer">
          <button class="btn" onClick={onClose}>
            {t('common.cancel')}
          </button>
          <button class="btn btn-primary" onClick={submit} disabled={busy || !name.trim()}>
            {t('rename.confirm')}
          </button>
        </div>
      </div>
    </div>
  );
}

interface DeleteDialogProps {
  session: SessionMetaWithProject;
  onClose: () => void;
  /** Called after a successful delete. */
  onDone: () => void;
}

export function DeleteDialog({ session, onClose, onDone }: DeleteDialogProps) {
  const t = useT();
  const [busy, setBusy] = useState(false);
  const name = session.name || session.id.slice(0, 8);

  async function confirm() {
    if (busy) return;
    setBusy(true);
    try {
      await deleteSession(session.project_hash, session.id);
      onDone();
      onClose();
    } catch {
      setBusy(false);
    }
  }

  return (
    <div
      class="modal-overlay"
      onClick={(e) => {
        if (e.target === e.currentTarget) onClose();
      }}
    >
      <div class="modal-card modal-card-sm">
        <div class="modal-header">
          <span>🗑</span>
          <h3>{t('delete.title')}</h3>
          <button class="ghost-btn modal-close" onClick={onClose} aria-label={t('common.cancel')}>
            ×
          </button>
        </div>
        <div class="modal-body">
          <p class="field-hint">{t('delete.body', { name })}</p>
        </div>
        <div class="modal-footer">
          <button class="btn" onClick={onClose}>
            {t('common.cancel')}
          </button>
          <button class="btn btn-danger" onClick={confirm} disabled={busy}>
            {t('delete.confirm')}
          </button>
        </div>
      </div>
    </div>
  );
}

interface ExportDialogProps {
  session: SessionMetaWithProject;
  onClose: () => void;
  /** Called after a successful export (currently just closes the menu). */
  onDone?: () => void;
}

/**
 * 导出会话为 Markdown 的进度/结果弹窗。
 *
 * 设计上是一个「进度+结果」弹窗而非静默下载：导出要走一次 GET 拉取全部消息，
 * 大会话可能需要一两秒，期间给用户反馈；失败时（如会话无消息、网络错误）
 * 在弹窗内显示已翻译的错误，避免点击后毫无反应让用户以为没生效。
 *
 * 成功后会触发浏览器下载（见 api.ts 的 triggerDownload），随后自动关闭弹窗。
 */
export function ExportDialog({ session, onClose, onDone }: ExportDialogProps) {
  const t = useT();
  const [busy, setBusy] = useState(true);
  const [error, setError] = useState<string | null>(null);

  useEffect(() => {
    let cancelled = false;
    setBusy(true);
    setError(null);
    exportSessionAsMarkdown(session.project_hash, session.id)
      .then(() => {
        if (cancelled) return;
        setBusy(false);
        onDone?.();
        // 下载由浏览器接管，立即关闭弹窗，不留空状态。
        onClose();
      })
      .catch((e: unknown) => {
        if (cancelled) return;
        setBusy(false);
        const raw = e instanceof Error ? e.message : String(e);
        // 约定：api.ts 对空会话抛 'NO_MESSAGES'，单独翻译。
        const msg = raw === 'NO_MESSAGES' ? t('export.noMessages') : t('export.failed', { msg: raw });
        setError(msg);
      });
    return () => {
      cancelled = true;
    };
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, []);

  return (
    <div
      class="modal-overlay"
      onClick={(e) => {
        if (e.target === e.currentTarget && !busy) onClose();
      }}
    >
      <div class="modal-card modal-card-sm">
        <div class="modal-header">
          <span>⬇</span>
          <h3>{t('sidebar.export')}</h3>
          <button class="ghost-btn modal-close" onClick={onClose} disabled={busy} aria-label={t('common.cancel')}>
            ×
          </button>
        </div>
        <div class="modal-body">
          {busy && <p class="field-hint">{t('settings.loading')}</p>}
          {error && <div class="modal-error">{error}</div>}
        </div>
        <div class="modal-footer">
          <button class="btn" onClick={onClose} disabled={busy}>
            {t('common.cancel')}
          </button>
        </div>
      </div>
    </div>
  );
}

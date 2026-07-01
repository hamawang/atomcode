import { useState, useCallback, useRef, useEffect } from 'preact/hooks';
import { useT } from '../settings';
import { copyToClipboard } from '../lib/clipboard';
import type { MsgKey } from '../i18n';

interface CopyButtonProps {
  /** Markdown text to copy to the clipboard on click. */
  text: string;
  /** Optional extra class names appended to the base class. */
  class?: string;
  /** i18n key for the tooltip title. Defaults to `chat.copyTitle` ("copy
   *  this reply as markdown"), which suits assistant replies. Pass
   *  `chat.copyTitleUser` for user-sent messages so the tooltip doesn't
   *  say "reply" about the user's own input. */
  titleKey?: MsgKey;
}

/**
 * Per-message "copy markdown" button.
 * Copies the message source text and shows a transient "Copied" confirmation.
 * Visually echoes the existing per-code-block `.copy-button` style so the two
 * copy affordances feel like one family.
 */
export function CopyButton({ text, class: extra, titleKey = 'chat.copyTitle' }: CopyButtonProps) {
  const t = useT();
  const [copied, setCopied] = useState(false);
  // Persist the "Copied" reset timer across renders so rapid re-clicks clear
  // the previous timer before setting a new one — otherwise the first timer
  // fires early and the confirmation vanishes before the full 1.2s elapses.
  const timerRef = useRef<ReturnType<typeof setTimeout> | null>(null);

  useEffect(() => {
    // Clear any pending timer on unmount to avoid setting state after teardown.
    return () => {
      if (timerRef.current !== null) clearTimeout(timerRef.current);
    };
  }, []);

  const onClick = useCallback(async (e: MouseEvent) => {
    e.stopPropagation();
    const ok = await copyToClipboard(text);
    if (!ok) return;
    if (timerRef.current !== null) clearTimeout(timerRef.current);
    setCopied(true);
    timerRef.current = setTimeout(() => {
      timerRef.current = null;
      setCopied(false);
    }, 1200);
  }, [text]);

  return (
    <button
      type="button"
      class={'msg-copy-button' + (extra ? ' ' + extra : '')}
      title={t(titleKey)}
      aria-label={copied ? t('chat.copied') : t('chat.copy')}
      onClick={onClick}
    >
      {copied ? t('chat.copied') : t('chat.copy')}
    </button>
  );
}

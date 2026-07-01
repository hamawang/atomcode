import { useState, useCallback } from 'preact/hooks';
import { useT } from '../settings';
import { copyToClipboard } from '../lib/clipboard.ts';

interface CopyButtonProps {
  /** Markdown text to copy to the clipboard on click. */
  text: string;
  /** Optional extra class names appended to the base class. */
  class?: string;
}

/**
 * Per-assistant-message "copy markdown" button.
 * Copies the full reply source text and shows a transient "Copied" confirmation.
 * Visually echoes the existing per-code-block `.copy-button` style so the two
 * copy affordances feel like one family.
 */
export function CopyButton({ text, class: extra }: CopyButtonProps) {
  const t = useT();
  const [copied, setCopied] = useState(false);

  const onClick = useCallback(async (e: MouseEvent) => {
    e.stopPropagation();
    const ok = await copyToClipboard(text);
    if (!ok) return;
    setCopied(true);
    window.setTimeout(() => setCopied(false), 1200);
  }, [text]);

  return (
    <button
      type="button"
      class={'msg-copy-button' + (extra ? ' ' + extra : '')}
      title={t('chat.copyTitle')}
      aria-label={t('chat.copy')}
      onClick={onClick}
    >
      {copied ? t('chat.copied') : t('chat.copy')}
    </button>
  );
}

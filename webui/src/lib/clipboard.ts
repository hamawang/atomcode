/**
 * Copy text to the clipboard. Returns true on success.
 *
 * Pure helper extracted from CopyButton.tsx so the success/failure logic is
 * unit-testable without a JSX/TSX loader — Node's native TS support handles
 * `.ts` but not `.tsx`, and the copy logic has no JSX in it anyway.
 *
 * @param text  Text to copy.
 * @returns true if the text was written, false if the clipboard API was
 *          missing, rejected, or threw (e.g. insecure context / permissions),
 *          or if `text` was empty.
 */
export async function copyToClipboard(text: string): Promise<boolean> {
  if (!text) return false;
  try {
    if (!navigator?.clipboard?.writeText) return false;
    await navigator.clipboard.writeText(text);
    return true;
  } catch {
    return false;
  }
}

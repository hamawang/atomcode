import { test } from 'node:test';
import assert from 'node:assert';
import { copyToClipboard } from '../lib/clipboard.ts';

// Minimal `navigator.clipboard` stub. Node's test runner has no DOM, so we
// stub `navigator.clipboard` on globalThis.navigator (a read-only getter in
// Node ≥21, hence defineProperty) and restore it after each test.
let written: string[] = [];
let shouldReject = false;

function setClipboard(stub: { writeText: (s: string) => Promise<void> } | null) {
  // `navigator` is a read-only getter on globalThis in Node ≥21; reach the
  // actual navigator instance and define `clipboard` directly on it.
  const nav = globalThis.navigator as unknown as Record<string, unknown>;
  if (stub) {
    Object.defineProperty(nav, 'clipboard', {
      value: stub,
      configurable: true,
      writable: true,
    });
  } else {
    delete nav.clipboard;
  }
}

test('copyToClipboard writes the text and returns true', async () => {
  written = [];
  shouldReject = false;
  setClipboard({
    writeText: async (s: string) => {
      if (shouldReject) throw new Error('denied');
      written.push(s);
    },
  });
  const ok = await copyToClipboard('# Hello\nworld');
  assert.equal(ok, true);
  assert.deepEqual(written, ['# Hello\nworld']);
  setClipboard(null);
});

test('copyToClipboard returns false for empty text (no clipboard call)', async () => {
  written = [];
  setClipboard({ writeText: async () => { written.push('SHOULD_NOT_BE_CALLED'); } });
  const ok = await copyToClipboard('');
  assert.equal(ok, false);
  assert.equal(written.length, 0, 'empty text must not reach the clipboard');
  setClipboard(null);
});

test('copyToClipboard returns false when clipboard rejects (permissions/insecure context)', async () => {
  shouldReject = true;
  setClipboard({ writeText: async () => { throw new Error('denied'); } });
  const ok = await copyToClipboard('some reply');
  assert.equal(ok, false, 'a rejected clipboard write must surface as failure');
  shouldReject = false;
  setClipboard(null);
});

test('copyToClipboard returns false when the clipboard API is absent', async () => {
  // No clipboard property at all — e.g. older browsers or insecure contexts.
  setClipboard(null);
  const ok = await copyToClipboard('some reply');
  assert.equal(ok, false, 'missing navigator.clipboard must fail gracefully');
});

import { readFileSync } from 'node:fs';
import { resolve } from 'node:path';

import { afterEach, describe, expect, it, vi } from 'vitest';

// The script the shell runs in the editor window before closing it (src-tauri/src/ask_guard.js),
// run here in a DOM against the two ways an editor installs its "unsaved work" guard.
const SCRIPT = readFileSync(resolve(__dirname, '../../src-tauri/src/ask_guard.js'), 'utf8');

async function ask(): Promise<boolean> {
  const invoke = vi.fn().mockResolvedValue(undefined);
  (window as unknown as Record<string, unknown>).__TAURI_INTERNALS__ = { invoke };
  new Function(`${SCRIPT}(5);`)();
  await vi.waitFor(() => expect(invoke).toHaveBeenCalled());
  expect(invoke).toHaveBeenCalledTimes(1);
  expect(invoke.mock.calls[0][0]).toBe('editor_close_answer');
  const sent = invoke.mock.calls[0][1] as { question: number; answer: string };
  expect(sent.question).toBe(5);
  expect(['clean', 'dirty']).toContain(sent.answer);
  return sent.answer === 'dirty';
}

const listeners: EventListener[] = [];
function listen(listener: EventListener) {
  listeners.push(listener);
  window.addEventListener('beforeunload', listener);
}

afterEach(() => {
  listeners.splice(0).forEach((l) => window.removeEventListener('beforeunload', l));
  window.onbeforeunload = null;
  delete (window as unknown as Record<string, unknown>).__TAURI_INTERNALS__;
});

describe('asking the editor about unsaved work', () => {
  it('is clean when the page has no guard', async () => {
    expect(await ask()).toBe(false);
  });

  // ThingBlock 0.9 (use-leave-page-prompt.ts).
  it('sees a guard added with addEventListener that calls preventDefault', async () => {
    listen((event) => event.preventDefault());
    expect(await ask()).toBe(true);
  });

  it('is clean when a listener does not object', async () => {
    listen(() => {});
    expect(await ask()).toBe(false);
  });

  // ThingBlock 0.8 sets window.onbeforeunload.
  it.each([
    ['returns a message', () => 'unsaved'],
    ['returns true', () => true],
    ['sets returnValue', (e: BeforeUnloadEvent) => void (e.returnValue = 'unsaved')],
    ['calls preventDefault', (e: BeforeUnloadEvent) => e.preventDefault()],
  ])('sees a window.onbeforeunload guard that %s', async (_name, guard) => {
    window.onbeforeunload = guard as unknown as OnBeforeUnloadEventHandler;
    expect(await ask()).toBe(true);
  });

  it('is clean when window.onbeforeunload returns nothing', async () => {
    window.onbeforeunload = () => undefined;
    expect(await ask()).toBe(false);
  });

  it('assumes unsaved work when the onbeforeunload guard throws', async () => {
    window.onbeforeunload = () => {
      throw new Error('broken page');
    };
    expect(await ask()).toBe(true);
  });

  it('assumes unsaved work when a listener throws', async () => {
    // The throw is reported to the window "error" event, not to the code that dispatched.
    const quiet = (event: Event) => event.preventDefault();
    window.addEventListener('error', quiet);
    listen(() => {
      throw new Error('broken page');
    });
    expect(await ask()).toBe(true);
    window.removeEventListener('error', quiet);
  });
});

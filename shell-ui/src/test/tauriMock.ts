import { act } from '@testing-library/react';
import { vi } from 'vitest';

type Handler = (args: Record<string, unknown>) => unknown;

/** What the mocked `invoke` answers, by command name. Anything not set answers `undefined`. */
export const handlers = new Map<string, Handler>();
/** Every command sent, in order. */
export const calls: Array<{ cmd: string; args: Record<string, unknown> }> = [];
const listeners = new Map<string, Array<(event: { payload: unknown }) => void>>();

export const invokeMock = vi.fn(async (cmd: string, args: Record<string, unknown> = {}) => {
  calls.push({ cmd, args });
  const handler = handlers.get(cmd);
  return handler ? handler(args) : undefined;
});

export const listenMock = vi.fn(async (name: string, callback: (event: { payload: unknown }) => void) => {
  listeners.set(name, [...(listeners.get(name) ?? []), callback]);
  return () => {
    listeners.set(name, (listeners.get(name) ?? []).filter((c) => c !== callback));
  };
});

/** Deliver a Tauri event to everyone listening. */
export function emit(name: string, payload: unknown) {
  (listeners.get(name) ?? []).forEach((callback) => callback({ payload }));
}

export function reset() {
  handlers.clear();
  calls.length = 0;
  listeners.clear();
  invokeMock.mockClear();
  listenMock.mockClear();
  handlers.set('identity_state', () => ({ state: 'guest', remembered: false }));
  handlers.set('editor_is_open', () => false);
  // No programming window: nothing to close.
  handlers.set('close_editor_for_sign_out', () => true);
  handlers.set('shell_capabilities', () => ({ devices: false, notebook: true, pair: 'test' }));
}

export const called = (cmd: string) => calls.filter((c) => c.cmd === cmd);

/** Let the shell's first answers arrive: until then the screen does not know whether anyone is signed in. */
export const shellAnswered = () => act(async () => {});

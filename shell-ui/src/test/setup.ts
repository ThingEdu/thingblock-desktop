import '@testing-library/jest-dom/vitest';
import { cleanup } from '@testing-library/react';
import { afterEach, beforeEach, vi } from 'vitest';

import { invokeMock, listenMock, reset } from './tauriMock';

vi.mock('@tauri-apps/api/core', () => ({
  invoke: (cmd: string, args?: Record<string, unknown>) => invokeMock(cmd, args),
}));
vi.mock('@tauri-apps/api/app', () => ({
  getVersion: async () => '9.8.7-preview-20260101.3',
}));
vi.mock('@tauri-apps/api/event', () => ({
  listen: (name: string, callback: (event: { payload: unknown }) => void) => listenMock(name, callback),
}));

// A plain in-memory localStorage: the one Node and jsdom provide differs between versions.
function memoryStorage(): Storage {
  const items = new Map<string, string>();
  return {
    get length() {
      return items.size;
    },
    clear: () => items.clear(),
    getItem: (key: string) => items.get(key) ?? null,
    key: (index: number) => Array.from(items.keys())[index] ?? null,
    removeItem: (key: string) => void items.delete(key),
    setItem: (key: string, value: string) => void items.set(key, String(value)),
  };
}

beforeEach(() => {
  Object.defineProperty(window, 'localStorage', { value: memoryStorage(), configurable: true });
  reset();
});

afterEach(() => {
  cleanup();
  vi.useRealTimers();
});

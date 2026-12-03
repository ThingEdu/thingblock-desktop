import '@testing-library/jest-dom/vitest';
import { cleanup } from '@testing-library/react';
import { afterEach, beforeEach, vi } from 'vitest';

import { invokeMock, listenMock, reset } from './tauriMock';

vi.mock('@tauri-apps/api/core', () => ({
  invoke: (cmd: string, args?: Record<string, unknown>) => invokeMock(cmd, args),
}));
vi.mock('@tauri-apps/api/event', () => ({
  listen: (name: string, callback: (event: { payload: unknown }) => void) => listenMock(name, callback),
}));

beforeEach(() => {
  reset();
});

afterEach(() => {
  cleanup();
  vi.useRealTimers();
});

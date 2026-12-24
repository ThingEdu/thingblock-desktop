import { act, render, screen } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import { describe, expect, it, vi } from 'vitest';

import { App } from './App';
import { RESTORE_PATIENCE_MS } from './GuestScreen';
import { called, emit, handlers, shellAnswered } from './test/tauriMock';

const restoring = { state: 'guest', remembered: false, restoring: true };

describe('a kept session that takes long to come back', () => {
  it('says why after a few seconds and offers to sign in again, instead of waiting for ever', async () => {
    vi.useFakeTimers({ shouldAdvanceTime: true });
    try {
      handlers.set('identity_state', () => restoring);
      handlers.set('identity_restore_skip', () => {
        emit('identity://changed', { state: 'guest', remembered: false });
      });
      render(<App />);
      await shellAnswered();
      expect(screen.getByText(/Đang kiểm tra/)).toBeInTheDocument();
      expect(screen.queryByRole('button', { name: 'Đăng nhập lại' })).toBeNull();
      await act(() => vi.advanceTimersByTimeAsync(RESTORE_PATIENCE_MS));
      expect(screen.getByText(/«Luôn cho phép»/)).toBeInTheDocument();
      await userEvent.click(screen.getByRole('button', { name: 'Đăng nhập lại' }));
      expect(called('identity_restore_skip')).toHaveLength(1);
      expect(screen.queryByText(/Đang kiểm tra/)).toBeNull();
      expect(screen.getByRole('button', { name: 'Đăng nhập' })).toBeInTheDocument();
    } finally {
      vi.useRealTimers();
    }
  });
});

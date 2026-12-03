import { render, screen } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import { describe, expect, it } from 'vitest';

import { App } from './App';
import { called, handlers } from './test/tauriMock';

describe('home screen', () => {
  it('shows the four tiles and the guest account', async () => {
    render(<App />);
    expect(screen.getByRole('button', { name: 'Lập trình tự do' })).toBeEnabled();
    expect(screen.getByRole('button', { name: 'Nạp robot thật' })).toBeEnabled();
    expect(screen.getByRole('button', { name: /Học từ đầu/ })).toBeDisabled();
    expect(screen.getByRole('button', { name: /Luyện thi FanRoc/ })).toBeDisabled();
    expect(screen.getAllByText('Sắp có')).toHaveLength(2);
    expect(screen.getByText('Khách')).toBeInTheDocument();
    expect(screen.getByRole('button', { name: 'Đăng nhập' })).toBeInTheDocument();
  });

  it('opens the programming window from the first two tiles', async () => {
    render(<App />);
    await userEvent.click(screen.getByRole('button', { name: 'Lập trình tự do' }));
    await userEvent.click(screen.getByRole('button', { name: 'Nạp robot thật' }));
    expect(called('open_editor')).toHaveLength(2);
  });

  it('says so when the programming window cannot be opened', async () => {
    handlers.set('open_editor', () => {
      throw new Error('boom');
    });
    render(<App />);
    await userEvent.click(screen.getByRole('button', { name: 'Lập trình tự do' }));
    expect(await screen.findByRole('alert')).toHaveTextContent('Không mở được cửa sổ lập trình');
  });
});

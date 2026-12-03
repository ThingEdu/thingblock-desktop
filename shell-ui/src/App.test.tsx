import { render, screen } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import { beforeEach, describe, expect, it, vi } from 'vitest';

const invoke = vi.fn();
vi.mock('@tauri-apps/api/core', () => ({ invoke: (...args: unknown[]) => invoke(...args) }));

import { App } from './App';

describe('home screen', () => {
  beforeEach(() => {
    invoke.mockReset();
    invoke.mockResolvedValue(undefined);
  });

  it('shows the four tiles and the guest account', () => {
    render(<App />);
    expect(screen.getByRole('button', { name: 'Lập trình tự do' })).toBeEnabled();
    expect(screen.getByRole('button', { name: 'Nạp robot thật' })).toBeEnabled();
    expect(screen.getByRole('button', { name: /Học từ đầu/ })).toBeDisabled();
    expect(screen.getByRole('button', { name: /Luyện thi FanRoc/ })).toBeDisabled();
    expect(screen.getAllByText('Sắp có')).toHaveLength(2);
    expect(screen.getByText('Khách')).toBeInTheDocument();
  });

  it('opens the programming window from the first tile', async () => {
    render(<App />);
    await userEvent.click(screen.getByRole('button', { name: 'Lập trình tự do' }));
    expect(invoke).toHaveBeenCalledWith('open_editor');
  });

  it('says so when the programming window cannot be opened', async () => {
    invoke.mockRejectedValue(new Error('boom'));
    render(<App />);
    await userEvent.click(screen.getByRole('button', { name: 'Lập trình tự do' }));
    expect(await screen.findByRole('alert')).toHaveTextContent('Không mở được cửa sổ lập trình');
  });
});

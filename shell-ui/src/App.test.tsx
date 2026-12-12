import { act, render, screen, waitFor } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import { describe, expect, it } from 'vitest';

import { App } from './App';
import { called, emit, handlers } from './test/tauriMock';

const adult = { state: 'signed_in', kind: 'adult', displayName: 'Cô Lan', remembered: false };

describe('home screen', () => {
  it('hides the Notebook tile when the build has no server pair, and shows no Devices tile without the service', async () => {
    handlers.set('shell_capabilities', () => ({ devices: false, notebook: false, pair: null }));
    render(<App />);
    expect(await screen.findByRole('button', { name: 'ThingBlock' })).toBeInTheDocument();
    await waitFor(() => expect(called('shell_capabilities')).toHaveLength(1));
    expect(screen.queryByRole('button', { name: /Sổ tay/ })).toBeNull();
    expect(screen.queryByText('Thiết bị')).toBeNull();
  });

  it('shows exactly two tiles, no device tile, and the sign-in box for a guest', async () => {
    render(<App />);
    const names = screen.getAllByRole('button').map((b) => b.textContent);
    expect(screen.getByRole('button', { name: 'ThingBlock' })).toBeEnabled();
    expect(await screen.findByRole('button', { name: /Sổ tay/ })).toBeEnabled();
    expect(screen.queryByText('Thiết bị')).toBeNull();
    expect(screen.queryByText('Sắp có')).toBeNull();
    expect(screen.queryByText('Khách')).toBeNull();
    expect(screen.getByLabelText('Email hoặc mã học sinh')).toBeInTheDocument();
    expect(screen.queryByLabelText(/Ghi nhớ/)).toBeNull();
    expect(names.join(' ')).not.toMatch(/Ghi nhớ/);
  });

  it('says "Bản thử" on a test build and nothing on a release build', async () => {
    const { unmount } = render(<App />);
    expect(await screen.findByText('Bản thử')).toBeInTheDocument();
    unmount();
    handlers.set('shell_capabilities', () => ({ devices: false, notebook: true, pair: 'release' }));
    render(<App />);
    await screen.findByRole('button', { name: /Sổ tay/ });
    expect(screen.queryByText('Bản thử')).toBeNull();
  });

  it('opens the programming window without signing in', async () => {
    render(<App />);
    await userEvent.click(screen.getByRole('button', { name: 'ThingBlock' }));
    expect(called('open_editor')).toHaveLength(1);
    expect(called('notebook_open')).toHaveLength(0);
  });

  it('says so when the programming window cannot be opened', async () => {
    handlers.set('open_editor', () => {
      throw new Error('boom');
    });
    render(<App />);
    await userEvent.click(screen.getByRole('button', { name: 'ThingBlock' }));
    expect(await screen.findByRole('alert')).toHaveTextContent('Không mở được cửa sổ lập trình');
  });

  it('a guest pressing Sổ tay is sent to the email box, then the tile runs once after sign-in', async () => {
    handlers.set('notebook_open', () => ({ opened: 'handoff' }));
    render(<App />);
    await userEvent.click(await screen.findByRole('button', { name: /Sổ tay/ }));
    expect(screen.getByLabelText('Email hoặc mã học sinh')).toHaveFocus();
    expect(screen.getByText('Đăng nhập để dùng')).toBeInTheDocument();
    expect(called('notebook_open')).toHaveLength(0);

    await act(async () => emit('identity://changed', adult));
    expect(called('notebook_open')).toHaveLength(1);
    expect(await screen.findByText(/Đã mở trình duyệt. Làm xong thì quay lại đây./)).toBeInTheDocument();
    // Signing in again later does not open it a second time.
    await act(async () => emit('identity://changed', { ...adult, displayName: 'Cô Lan 2' }));
    expect(called('notebook_open')).toHaveLength(1);
  });

  it('a signed-in adult opens Sổ tay at once and sees the name and a sign-out button', async () => {
    handlers.set('identity_state', () => adult);
    handlers.set('notebook_open', () => ({ opened: 'handoff' }));
    render(<App />);
    expect(await screen.findByText('Cô Lan')).toBeInTheDocument();
    expect(screen.getByRole('button', { name: 'Đăng xuất' })).toBeInTheDocument();
    expect(screen.queryByLabelText('Email hoặc mã học sinh')).toBeNull();
    await userEvent.click(screen.getByRole('button', { name: /Sổ tay/ }));
    expect(called('notebook_open')).toHaveLength(1);
  });

  it('the visible sign-in box has at most 22 words', async () => {
    render(<App />);
    const box = document.querySelector('.signin-box') as HTMLElement;
    const words = (box.innerText ?? box.textContent ?? '').split(/\s+/).filter((w) => /[\p{L}]/u.test(w));
    expect(words.length).toBeLessThanOrEqual(22);
  });
});

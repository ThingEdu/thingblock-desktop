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

  it('has no "Bản thử" inside the page (the window title says it), and none of the old lines', async () => {
    render(<App />);
    await screen.findByRole('button', { name: /Sổ tay/ });
    for (const gone of ['Bản thử', 'Chưa có tài khoản?', 'Đăng nhập để dùng']) {
      expect(screen.queryByText(gone)).toBeNull();
    }
    expect(document.body.textContent).not.toContain('🔒');
    expect(screen.getByRole('img', { name: 'ThingEdu' })).toBeInTheDocument();
    expect(screen.getAllByRole('img', { name: 'Cần đăng nhập' })).toHaveLength(1);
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
    expect(await screen.findByText(/Không mở được cửa sổ lập trình/)).toBeInTheDocument();
  });

  it('a guest pressing Sổ tay is sent to the email box, then the tile runs once after sign-in', async () => {
    handlers.set('notebook_open', () => ({ opened: 'handoff' }));
    render(<App />);
    await userEvent.click(await screen.findByRole('button', { name: /Sổ tay/ }));
    expect(screen.getByLabelText('Email hoặc mã học sinh')).toHaveFocus();
    expect(called('notebook_open')).toHaveLength(0);

    await act(async () => emit('identity://changed', adult));
    expect(called('notebook_open')).toHaveLength(1);
    expect(await screen.findByText('Đã mở Sổ tay trong trình duyệt.')).toBeInTheDocument();
    // Signing in again later does not open it a second time.
    await act(async () => emit('identity://changed', { ...adult, displayName: 'Cô Lan 2' }));
    expect(called('notebook_open')).toHaveLength(1);
  });

  it('a signed-in adult has the first letter top right, three tiles and no sign-out here', async () => {
    handlers.set('identity_state', () => adult);
    handlers.set('shell_capabilities', () => ({ devices: true, notebook: true, pair: 'release' }));
    handlers.set('notebook_open', () => ({ opened: 'handoff' }));
    render(<App />);
    expect(await screen.findByRole('button', { name: 'Tài khoản' })).toHaveTextContent(/^C$/);
    expect(await screen.findByRole('button', { name: 'Thiết bị' })).toBeEnabled();
    expect(screen.queryByRole('button', { name: 'Đăng xuất' })).toBeNull();
    expect(screen.queryByLabelText('Email hoặc mã học sinh')).toBeNull();
    expect(screen.queryByRole('img', { name: 'Cần đăng nhập' })).toBeNull();
    const notebook = screen.getByRole('button', { name: 'Sổ tay' });
    expect(notebook.querySelector('[data-icon="ext"]')).not.toBeNull();
    expect(notebook).not.toHaveClass('te-tile-wide');
    await userEvent.click(notebook);
    expect(called('notebook_open')).toHaveLength(1);
    expect(await screen.findByText('Đã mở Sổ tay trong trình duyệt.')).toBeInTheDocument();
  });

  it('a student has no Devices tile and Sổ tay is as wide as ThingBlock', async () => {
    handlers.set('identity_state', () => ({ ...adult, kind: 'student' }));
    handlers.set('shell_capabilities', () => ({ devices: true, notebook: true, pair: 'release' }));
    render(<App />);
    await screen.findByRole('button', { name: 'Tài khoản' });
    expect(await screen.findByRole('button', { name: 'Sổ tay' })).toHaveClass('te-tile-wide');
    expect(screen.queryByRole('button', { name: /Thiết bị/ })).toBeNull();
  });

  it('keeps the Notebook error sentences', async () => {
    handlers.set('identity_state', () => adult);
    handlers.set('notebook_open', () => ({ opened: 'none', notice: 'browser' }));
    render(<App />);
    await screen.findByRole('button', { name: 'Tài khoản' });
    await userEvent.click(await screen.findByRole('button', { name: 'Sổ tay' }));
    expect(await screen.findByText('Không mở được trình duyệt.')).toBeInTheDocument();
  });

  it('offline: the dark pill, Thiết bị and Sổ tay off, ThingBlock works', async () => {
    handlers.set('identity_state', () => ({ ...adult, state: 'offline' }));
    handlers.set('shell_capabilities', () => ({ devices: true, notebook: true, pair: 'release' }));
    render(<App />);
    expect(await screen.findByText('Chưa có mạng')).toBeInTheDocument();
    expect(await screen.findByRole('button', { name: 'Thiết bị' })).toBeDisabled();
    expect(screen.getByRole('button', { name: 'Sổ tay' })).toBeDisabled();
    await userEvent.click(screen.getByRole('button', { name: 'ThingBlock' }));
    expect(called('open_editor')).toHaveLength(1);
  });

  it('session ran out: back to the sign-in with the email filled in and a short line', async () => {
    handlers.set('identity_state', () => adult);
    render(<App />);
    await userEvent.click(await screen.findByRole('button', { name: 'Tài khoản' }));
    await act(async () =>
      emit('identity://changed', { state: 'expired', remembered: false, email: 'co.lan@example.com' }),
    );
    expect(screen.getByLabelText('Email hoặc mã học sinh')).toHaveValue('co.lan@example.com');
    expect(screen.getByLabelText('Mật khẩu')).toHaveFocus();
    expect(screen.getByText('Hết phiên đăng nhập.')).toBeInTheDocument();
    expect(screen.queryByRole('button', { name: 'Đóng' })).toBeNull();
    await userEvent.click(screen.getByRole('button', { name: 'ThingBlock' }));
    expect(called('open_editor')).toHaveLength(1);
  });

  it('session ran out at start-up, with no email: an empty box', async () => {
    handlers.set('identity_state', () => ({ state: 'expired', remembered: false }));
    render(<App />);
    expect(await screen.findByText('Hết phiên đăng nhập.')).toBeInTheDocument();
    expect(screen.getByLabelText('Email hoặc mã học sinh')).toHaveValue('');
  });

  it('a disabled account keeps its sentence, on the sign-in card', async () => {
    handlers.set('identity_state', () => ({ state: 'expired', remembered: false, reason: 'disabled' }));
    render(<App />);
    expect(
      await screen.findByText('Tài khoản này đang bị khoá. Liên hệ email hỗ trợ ThingEdu hoặc quản trị trung tâm của bạn.'),
    ).toBeInTheDocument();
    expect(screen.queryByText('Hết phiên đăng nhập.')).toBeNull();
  });

  it('follows the language picked in the system menu, and ignores anything else', async () => {
    render(<App />);
    await screen.findByRole('button', { name: /Sổ tay/ });
    await act(async () => emit('shell://language', 'en'));
    expect(screen.getByLabelText('Email or student ID')).toBeInTheDocument();
    await act(async () => emit('shell://language', 'fr'));
    expect(screen.getByLabelText('Email or student ID')).toBeInTheDocument();
    await act(async () => emit('shell://language', 'vi'));
    expect(screen.getByLabelText('Email hoặc mã học sinh')).toBeInTheDocument();
  });
});

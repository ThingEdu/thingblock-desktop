import { act, render, screen, within } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import { describe, expect, it } from 'vitest';

import { App } from './App';
import { statusKey } from './devices';
import { called, emit, handlers } from './test/tauriMock';

const ready = { state: 'ready', signedIn: true, thingeduState: 'active', profile: 'test' } as const;
const adult = { state: 'signed_in', kind: 'adult', displayName: 'Cô Lan', remembered: true };

describe('Devices tile', () => {
  it('is not there while the device service is not up', async () => {
    render(<App />);
    await screen.findByRole('button', { name: /Sổ tay/ });
    expect(screen.queryByText('Thiết bị')).toBeNull();
  });

  it('appears when the service reports ready and goes when it stops', async () => {
    let devices = false;
    handlers.set('shell_capabilities', () => ({ devices, notebook: true, pair: 'test' }));
    render(<App />);
    await screen.findByRole('button', { name: /Sổ tay/ });
    expect(screen.queryByText('Thiết bị')).toBeNull();
    devices = true;
    await act(async () => emit('devices://changed', ready));
    expect(await screen.findByRole('button', { name: /Thiết bị/ })).toBeInTheDocument();
    devices = false;
    await act(async () => emit('devices://changed', { ...ready, state: 'stopped' }));
    expect(screen.queryByRole('button', { name: /Thiết bị/ })).toBeNull();
  });

  it('a student does not see it, even with the service up', async () => {
    handlers.set('shell_capabilities', () => ({ devices: true, notebook: true, pair: 'test' }));
    handlers.set('identity_state', () => ({ ...adult, kind: 'student' }));
    render(<App />);
    await screen.findByRole('button', { name: /Sổ tay/ });
    expect(screen.queryByText('Thiết bị')).toBeNull();
  });

  it('a guest pressing it is sent to the email box, then the screen opens once after sign-in', async () => {
    handlers.set('shell_capabilities', () => ({ devices: true, notebook: true, pair: 'test' }));
    handlers.set('devices_state', () => ready);
    render(<App />);
    await userEvent.click(await screen.findByRole('button', { name: /Thiết bị/ }));
    expect(screen.getByLabelText('Email hoặc mã học sinh')).toHaveFocus();
    expect(screen.getByText('Đăng nhập để dùng')).toBeInTheDocument();
    await act(async () => emit('identity://changed', adult));
    expect(await screen.findByRole('dialog', { name: 'Thiết bị' })).toBeInTheDocument();
    expect(await screen.findByText('Đã kết nối')).toBeInTheDocument();
    await userEvent.keyboard('{Escape}');
    expect(screen.queryByRole('dialog')).toBeNull();
  });

  it('lists the devices read-only once the service is ready and signed in', async () => {
    handlers.set('shell_capabilities', () => ({ devices: true, notebook: true, pair: 'test' }));
    handlers.set('identity_state', () => adult);
    handlers.set('devices_state', () => ready);
    handlers.set('devices_list', () => ({
      devices: [
        { id: 'l1', name: 'Đèn bàn', kind: 'light', room: 'Lab', power: 'on' },
        { id: 's2', name: 'Cảm biến', kind: 'sensor', room: null, power: 'unknown' },
      ],
    }));
    render(<App />);
    await userEvent.click(await screen.findByRole('button', { name: /Thiết bị/ }));
    expect(await screen.findByText('Đèn bàn')).toBeInTheDocument();
    expect(screen.getByText(/Lab/)).toBeInTheDocument();
    expect(screen.getByText('Bật')).toBeInTheDocument();
    expect(screen.getByText('Chưa rõ')).toBeInTheDocument();
    // Read-only: nothing here can switch a device.
    const dialog = screen.getByRole('dialog', { name: 'Thiết bị' });
    expect(dialog.querySelectorAll('input, [role="switch"]').length).toBe(0);
    expect(dialog.querySelectorAll('button').length).toBe(2); // the × and Đóng
  });

  it('shows the empty state, and "sign in again" when the service has nobody signed in', async () => {
    handlers.set('shell_capabilities', () => ({ devices: true, notebook: true, pair: 'test' }));
    handlers.set('identity_state', () => adult);
    handlers.set('devices_state', () => ready);
    handlers.set('devices_list', () => ({ devices: [] }));
    const { unmount } = render(<App />);
    await userEvent.click(await screen.findByRole('button', { name: /Thiết bị/ }));
    expect(await screen.findByText('Chưa có thiết bị')).toBeInTheDocument();
    expect(screen.getByText('Muốn thêm thiết bị? Dùng ThingEdu trên điện thoại.')).toBeInTheDocument();
    unmount();

    handlers.set('devices_list', () => {
      throw 'not_signed_in';
    });
    render(<App />);
    await userEvent.click(await screen.findByRole('button', { name: /Thiết bị/ }));
    expect(await screen.findByText('Cần đăng nhập lại')).toBeInTheDocument();
  });

  it('says what the service is doing', () => {
    expect(statusKey(null)).toBe('devices.status.connecting');
    expect(statusKey({ ...ready, state: 'starting' })).toBe('devices.status.connecting');
    expect(statusKey(ready)).toBe('devices.status.ok');
    expect(statusKey({ ...ready, signedIn: false })).toBe('devices.status.relogin');
    expect(statusKey({ ...ready, thingeduState: 'error' })).toBe('devices.status.relogin');
    expect(statusKey({ ...ready, state: 'mismatch' })).toBe('devices.status.mismatch');
    expect(statusKey({ ...ready, state: 'failed' })).toBe('devices.status.down');
  });
});

describe('the password box on the Devices screen', () => {
  const noSession = { ...ready, signedIn: false, thingeduState: 'none' } as const;

  function setup(extra: Record<string, () => unknown> = {}) {
    handlers.set('shell_capabilities', () => ({ devices: true, notebook: true, pair: 'test' }));
    handlers.set('identity_state', () => adult);
    handlers.set('devices_state', () => noSession);
    for (const [cmd, fn] of Object.entries(extra)) handlers.set(cmd, fn);
  }

  const open = async () => {
    render(<App />);
    await userEvent.click(await screen.findByRole('button', { name: /Thiết bị/ }));
    return screen.findByRole('dialog', { name: 'Thiết bị' });
  };

  it('asks for the password instead of a dead end, signs in, and then shows the list', async () => {
    let signedIn = false;
    setup({
      devices_sign_in: () => {
        signedIn = true;
      },
      devices_list: () => ({ devices: [{ id: 'l1', name: 'Đèn bàn', kind: 'light', room: 'Lab', power: 'on' }] }),
    });
    const dialog = await open();
    expect(await within(dialog).findByText('Nhập mật khẩu để dùng thiết bị')).toBeInTheDocument();
    expect(within(dialog).queryByText('Cần đăng nhập lại')).toBeNull();
    await userEvent.type(within(dialog).getByLabelText('Mật khẩu'), 'mat-khau-1');
    await userEvent.click(within(dialog).getByRole('button', { name: 'Tiếp tục' }));

    expect(called('devices_sign_in')[0].args).toEqual({ password: 'mat-khau-1', email: null });
    expect(within(dialog).getByLabelText('Mật khẩu')).toHaveValue('');
    // The service reports it is signed in: the list replaces the box.
    handlers.set('devices_state', () => ready);
    await act(async () => emit('devices://changed', ready));
    expect(signedIn).toBe(true);
    expect(await screen.findByText('Đèn bàn')).toBeInTheDocument();
    expect(screen.queryByText('Nhập mật khẩu để dùng thiết bị')).toBeNull();
  });

  it('says "Mật khẩu chưa đúng." for a wrong password, keeps the box, and does not touch the session', async () => {
    setup({
      devices_sign_in: () => {
        throw 'wrong_password';
      },
    });
    const dialog = await open();
    await userEvent.type(await within(dialog).findByLabelText('Mật khẩu'), 'sai');
    await userEvent.click(within(dialog).getByRole('button', { name: 'Tiếp tục' }));
    expect(await within(dialog).findByText('Mật khẩu chưa đúng.')).toBeInTheDocument();
    expect(within(dialog).getByLabelText('Mật khẩu')).toBeInTheDocument();
    expect(called('identity_logout')).toHaveLength(0);
    expect(called('identity_login')).toHaveLength(0);
    // The home screen still shows the person signed in.
    expect(screen.getAllByText('Cô Lan').length).toBeGreaterThan(0);
  });

  it('shows the service\'s own wait after too many tries', async () => {
    setup();
    handlers.set('devices_state', () => ({ ...noSession, thingeduState: 'error', retryAfterSec: 17 }));
    const dialog = await open();
    expect(await within(dialog).findByText('Thử lại sau 17 giây.')).toBeInTheDocument();
  });

  it('Huỷ closes the screen and sends nothing', async () => {
    setup();
    const dialog = await open();
    await userEvent.type(await within(dialog).findByLabelText('Mật khẩu'), 'x');
    await userEvent.click(within(dialog).getByRole('button', { name: 'Huỷ' }));
    expect(screen.queryByRole('dialog')).toBeNull();
    expect(called('devices_sign_in')).toHaveLength(0);
  });

  it('asks for the e-mail once when an older session does not have it', async () => {
    let attempts = 0;
    setup({
      devices_sign_in: () => {
        attempts += 1;
        if (attempts === 1) throw 'need_email';
      },
    });
    const dialog = await open();
    await userEvent.type(await within(dialog).findByLabelText('Mật khẩu'), 'mk');
    await userEvent.click(within(dialog).getByRole('button', { name: 'Tiếp tục' }));
    const email = await within(dialog).findByLabelText('Email');
    await userEvent.type(email, 'co.lan@example.com');
    await userEvent.type(within(dialog).getByLabelText('Mật khẩu'), 'mk');
    await userEvent.click(within(dialog).getByRole('button', { name: 'Tiếp tục' }));
    expect(called('devices_sign_in')[1].args).toEqual({ password: 'mk', email: 'co.lan@example.com' });
  });

  it('shows no box while the service is not ready, and none to a student', async () => {
    setup();
    handlers.set('devices_state', () => ({ ...noSession, state: 'starting' }));
    const dialog = await open();
    expect(await within(dialog).findByText('Đang kết nối…')).toBeInTheDocument();
    expect(within(dialog).queryByLabelText('Mật khẩu')).toBeNull();
  });

  it('right after a sign-in it says it is connecting, asks nothing, then lists by itself', async () => {
    setup({ devices_list: () => ({ devices: [{ id: 'l1', name: 'Đèn bàn', kind: 'light', room: 'Lab', power: 'on' }] }) });
    handlers.set('devices_state', () => ({ ...noSession, signingIn: true }));
    const dialog = await open();
    expect(await within(dialog).findByText('Đang kết nối thiết bị…')).toBeInTheDocument();
    expect(within(dialog).queryByLabelText('Mật khẩu')).toBeNull();
    expect(called('devices_list')).toHaveLength(0);
    // Signed in, but the sign-in has not finished: still no list.
    await act(async () => emit('devices://changed', { ...ready, signingIn: true }));
    expect(within(dialog).getByText('Đang kết nối thiết bị…')).toBeInTheDocument();
    expect(called('devices_list')).toHaveLength(0);
    await act(async () => emit('devices://changed', { ...ready, signingIn: false }));
    expect(await within(dialog).findByText('Đèn bàn')).toBeInTheDocument();
    expect(within(dialog).queryByLabelText('Mật khẩu')).toBeNull();
  });

  it('keeps the box that was sent while it connects, and gives "busy" its own sentence', async () => {
    let refuse: (code: string) => void = () => undefined;
    setup({
      devices_sign_in: () =>
        new Promise((_, reject) => {
          refuse = reject;
        }),
    });
    const dialog = await open();
    await userEvent.type(await within(dialog).findByLabelText('Mật khẩu'), 'mk');
    await userEvent.click(within(dialog).getByRole('button', { name: 'Tiếp tục' }));
    await act(async () => emit('devices://changed', { ...noSession, signingIn: true }));
    expect(within(dialog).getByText('Đang kết nối thiết bị…')).toBeInTheDocument();
    expect(within(dialog).getByRole('button', { name: 'Tiếp tục' })).toBeDisabled();
    await act(async () => emit('devices://changed', { ...noSession, signingIn: false }));
    await act(async () => refuse('busy'));
    expect(within(dialog).getByText('Thiết bị đang bận. Chờ vài giây rồi thử lại.')).toBeInTheDocument();
    expect(within(dialog).queryByText('Chưa kết nối được dịch vụ')).toBeNull();
  });

  it('a student has no Devices tile, so no box', async () => {
    setup();
    handlers.set('identity_state', () => ({ ...adult, kind: 'student' }));
    render(<App />);
    await screen.findByRole('button', { name: /Sổ tay/ });
    expect(screen.queryByRole('button', { name: /Thiết bị/ })).toBeNull();
  });

  it('an account with no location shows the empty state, not "sign in again"', async () => {
    setup();
    handlers.set('devices_state', () => ready);
    handlers.set('devices_list', () => {
      throw 'no_location';
    });
    const dialog = await open();
    expect(await within(dialog).findByText('Chưa có thiết bị')).toBeInTheDocument();
    expect(within(dialog).queryByText('Cần đăng nhập lại')).toBeNull();
    expect(within(dialog).queryByLabelText('Mật khẩu')).toBeNull();
  });
});

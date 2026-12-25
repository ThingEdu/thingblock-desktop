import { act, render, screen, within } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import { describe, expect, it } from 'vitest';

import { App } from './App';
import { byRoom } from './devices';
import { called, emit, handlers } from './test/tauriMock';

const lamp = { id: 'l1', name: 'Đèn bàn', kind: 'light', room: 'Lab', power: 'on' };
const ready = { state: 'ready', signedIn: true, thingeduState: 'active', profile: 'test' } as const;
const adult = { state: 'signed_in', kind: 'adult', displayName: 'Cô Lan', remembered: true };

/** The sidebar item; the home strip has the same name. */
const sideItem = async () =>
  within(await screen.findByRole('complementary')).findByRole('button', { name: 'Thiết bị trong lớp' });
const openDevices = async () => userEvent.click(await sideItem());
const atHome = () => screen.getByRole('heading', { name: 'Sản phẩm' });

describe('class devices in the frame', () => {
  it('appear when the service reports ready and go when it stops', async () => {
    let devices = false;
    handlers.set('shell_capabilities', () => ({ devices, notebook: true, pair: 'test' }));
    handlers.set('identity_state', () => adult);
    render(<App />);
    await screen.findByRole('complementary');
    expect(screen.queryByText('Thiết bị trong lớp')).toBeNull();
    devices = true;
    await act(async () => emit('devices://changed', ready));
    expect(await sideItem()).toBeInTheDocument();
    devices = false;
    await act(async () => emit('devices://changed', { ...ready, state: 'stopped' }));
    expect(screen.queryByText('Thiết bị trong lớp')).toBeNull();
  });

  const listed = async (devices: unknown[] | (() => unknown)) => {
    handlers.set('shell_capabilities', () => ({ devices: true, notebook: true, pair: 'test' }));
    handlers.set('identity_state', () => adult);
    handlers.set('devices_state', () => ready);
    handlers.set('devices_list', typeof devices === 'function' ? devices : () => ({ devices }));
    const view = render(<App />);
    await openDevices();
    return view;
  };

  it('lists by room, read-only: nothing on a row can be pressed, unknown says nothing', async () => {
    await listed([
      { id: 's2', name: 'Cảm biến', kind: 'sensor', room: null, power: 'unknown' },
      lamp,
      { id: 'p3', name: 'Ổ cắm', kind: 'plug', room: 'Lab', power: 'off' },
    ]);
    expect(await screen.findByText('Đèn bàn')).toBeInTheDocument();
    expect(screen.getAllByRole('heading', { level: 2 }).map((h) => h.textContent)).toEqual(['Lab', 'Chưa xếp nhóm']);
    expect(screen.getByText('Bật')).toBeInTheDocument();
    expect(screen.getByText('Tắt')).toBeInTheDocument();
    for (const gone of ['Chưa rõ', 'Ngoại tuyến', 'Đã kết nối']) expect(screen.queryByText(gone)).toBeNull();
    expect(document.querySelectorAll('.te-dot')).toHaveLength(2);
    expect(document.querySelectorAll('input, [role="switch"], button.te-row')).toHaveLength(0);
    // Back and refresh are the only buttons.
    expect(within(screen.getByRole('main')).getAllByRole('button').map((b) => b.getAttribute('aria-label'))).toEqual(['Quay lại', 'Làm mới']);
    expect(document.querySelector('[data-icon="bulb"]')).not.toBeNull();
    expect(document.querySelector('[data-icon="plug"]')).not.toBeNull();
  });

  it('"Làm mới" reads the state and the list again, and `‹` goes home', async () => {
    await listed([lamp]);
    await screen.findByText('Đèn bàn');
    const reads = called('devices_state').length;
    await userEvent.click(screen.getByRole('button', { name: 'Làm mới' }));
    expect(await screen.findByText('Đèn bàn')).toBeInTheDocument();
    // Once for the home strip, once for this screen, once for "Làm mới".
    expect(called('devices_list')).toHaveLength(3);
    expect(called('devices_state').length).toBeGreaterThan(reads);
    await userEvent.click(screen.getByRole('button', { name: 'Quay lại' }));
    expect(atHome()).toBeInTheDocument();
  });

  it('loading is a skeleton with no words; empty says where to add devices', async () => {
    const { unmount } = await listed(() => new Promise(() => undefined));
    expect(document.querySelectorAll('.te-skeleton').length).toBeGreaterThan(0);
    expect(document.querySelector('[aria-busy="true"]')).not.toBeNull();
    expect(screen.queryByText(/Đang kết nối/)).toBeNull();
    unmount();
    await listed([]);
    expect(await screen.findByText('Chưa có thiết bị')).toBeInTheDocument();
    expect(screen.getByText('Thêm bằng app ThingEdu trên điện thoại.')).toBeInTheDocument();
    expect(screen.queryByRole('button', { name: 'Làm mới' })).toBeNull();
  });

  it('a list that cannot be read is one line and "Thử lại"', async () => {
    let fail = true;
    await listed(() => {
      if (fail) throw 'not_signed_in';
      return { devices: [lamp] };
    });
    expect(await screen.findByRole('alert')).toHaveTextContent('Chưa kết nối được thiết bị');
    fail = false;
    await userEvent.click(screen.getByRole('button', { name: 'Thử lại' }));
    expect(await screen.findByText('Đèn bàn')).toBeInTheDocument();
  });

  it.each(['mismatch', 'failed', 'stopped'])('a service that is %s shows the same error', async (service) => {
    handlers.set('shell_capabilities', () => ({ devices: true, notebook: true, pair: 'test' }));
    handlers.set('identity_state', () => adult);
    handlers.set('devices_state', () => ({ ...ready, state: service }));
    render(<App />);
    await openDevices();
    expect(await screen.findByText('Chưa kết nối được thiết bị')).toBeInTheDocument();
    expect(screen.getByRole('button', { name: 'Thử lại' })).toBeInTheDocument();
  });

  it('groups by room in order of appearance, devices without a room last', () => {
    const d = (id: string, room: string | null) => ({ id, name: id, kind: '', room, power: 'on' as const });
    expect(byRoom([d('a', null), d('b', 'R2'), d('c', 'R1'), d('e', 'R2')]).map((g) => [g.room, g.devices.length])).toEqual([
      ['R2', 2],
      ['R1', 1],
      [null, 1],
    ]);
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

  const press = async () => {
    render(<App />);
    await openDevices();
  };
  const open = async () => {
    await press();
    return screen.findByRole('alertdialog', { name: 'Nhập mật khẩu để dùng thiết bị' });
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
    expect(within(dialog).getByLabelText('Mật khẩu')).toHaveFocus();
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
    expect(screen.queryByRole('alertdialog')).toBeNull();
    expect(atHome()).toBeInTheDocument();
    expect(called('devices_sign_in')).toHaveLength(0);
  });

  it('Enter in the box is "Tiếp tục", and Esc is "Huỷ"', async () => {
    setup({ devices_sign_in: () => undefined });
    const dialog = await open();
    await userEvent.type(within(dialog).getByLabelText('Mật khẩu'), 'mk{Enter}');
    expect(called('devices_sign_in')).toHaveLength(1);
    await userEvent.keyboard('{Escape}');
    expect(screen.queryByRole('alertdialog')).toBeNull();
    expect(atHome()).toBeInTheDocument();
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
    await press();
    expect(document.querySelectorAll('.te-skeleton').length).toBeGreaterThan(0);
    expect(screen.queryByRole('alertdialog')).toBeNull();
  });

  it('right after a sign-in it says it is connecting, asks nothing, then lists by itself', async () => {
    setup({ devices_list: () => ({ devices: [lamp] }) });
    handlers.set('devices_state', () => ({ ...noSession, signingIn: true }));
    await press();
    expect(await screen.findByText('Đang kết nối thiết bị…')).toBeInTheDocument();
    expect(screen.queryByRole('alertdialog')).toBeNull();
    expect(called('devices_list')).toHaveLength(0);
    // Signed in, but the sign-in has not finished: still no list.
    await act(async () => emit('devices://changed', { ...ready, signingIn: true }));
    expect(screen.getByText('Đang kết nối thiết bị…')).toBeInTheDocument();
    expect(called('devices_list')).toHaveLength(0);
    await act(async () => emit('devices://changed', { ...ready, signingIn: false }));
    expect(await screen.findByText('Đèn bàn')).toBeInTheDocument();
    expect(screen.queryByRole('alertdialog')).toBeNull();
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

  it('a student has no class devices, so no box', async () => {
    setup();
    handlers.set('identity_state', () => ({ ...adult, kind: 'student' }));
    render(<App />);
    await screen.findByRole('complementary');
    expect(screen.queryByText('Thiết bị trong lớp')).toBeNull();
  });

  it('an account with no location shows the empty state, not an error', async () => {
    setup();
    handlers.set('devices_state', () => ready);
    handlers.set('devices_list', () => {
      throw 'no_location';
    });
    await press();
    expect(await screen.findByText('Chưa có thiết bị')).toBeInTheDocument();
    expect(screen.queryByText('Chưa kết nối được thiết bị')).toBeNull();
    expect(screen.queryByRole('alertdialog')).toBeNull();
  });
});

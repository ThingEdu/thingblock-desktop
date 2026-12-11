import { act, render, screen } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import { describe, expect, it } from 'vitest';

import { App } from './App';
import { statusKey } from './devices';
import { emit, handlers } from './test/tauriMock';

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

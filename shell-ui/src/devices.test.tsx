import { act, render, screen, within } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import { describe, expect, it, vi } from 'vitest';

import { App } from './App';
import { roomsOf } from './devices';
import { called, emit, handlers } from './test/tauriMock';
import { DEVICES_POLL_MS, POLL_MS } from './useClassDevices';

const channel = (element: number, label: string, power: string) => ({ element, label, power });
const lamp = { id: 'l1', name: 'Đèn bàn', kind: 'light', room: 'Lab', power: 'on', channels: [channel(1, '', 'on')], capabilities: ['power'] };
const plug = { id: 'p3', name: 'Ổ cắm', kind: 'plug', room: 'Góc robot', power: 'off', channels: [channel(1, '', 'off')], capabilities: ['power'] };
const gang = { id: 's2', name: 'Công tắc 2 kênh', kind: 'switch', room: 'Lab', power: 'on', channels: [channel(1, 'Đèn bảng', 'on'), channel(2, 'Quạt', 'off')], capabilities: ['power'] };
const sensor = { id: 't4', name: 'Cảm biến', kind: 'sensor', room: null, power: 'unknown', channels: [channel(1, '', 'unknown')], capabilities: ['sensor'] };
const ready = { state: 'ready', signedIn: true, thingeduState: 'active', profile: 'test' } as const;
const adult = { state: 'signed_in', kind: 'adult', displayName: 'Cô Lan', remembered: true };

/** The sidebar item; the home strip has the same name. */
const sideItem = async () =>
  within(await screen.findByRole('complementary')).findByRole('button', { name: 'Thiết bị thông minh' });
const openDevices = async () => userEvent.click(await sideItem());
const atHome = () => screen.getByRole('heading', { name: 'Sản phẩm' });

describe('class devices in the frame', () => {
  it('appear when the service reports ready and go when it stops', async () => {
    let devices = false;
    handlers.set('shell_capabilities', () => ({ devices, notebook: true, pair: 'test' }));
    handlers.set('identity_state', () => adult);
    render(<App />);
    await screen.findByRole('complementary');
    expect(screen.queryByText('Thiết bị thông minh')).toBeNull();
    devices = true;
    await act(async () => emit('devices://changed', ready));
    expect(await sideItem()).toBeInTheDocument();
    devices = false;
    await act(async () => emit('devices://changed', { ...ready, state: 'stopped' }));
    expect(screen.queryByText('Thiết bị thông minh')).toBeNull();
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

  const card = (name: string) => screen.getByRole('article', { name });
  const inMain = () => within(screen.getByRole('main'));

  it('AC4: title, chips from the groups, kinds with their counts, a footer per card', async () => {
    await listed([sensor, lamp, plug, gang]);
    expect(await screen.findByRole('heading', { level: 1, name: 'Thiết bị thông minh' })).toBeInTheDocument();
    expect(inMain().getAllByRole('radio').map((c) => c.textContent)).toEqual(['Tất cả', 'Lab', 'Góc robot', 'Chưa xếp nhóm']);
    await screen.findByRole('article', { name: 'Đèn bàn' });
    expect(inMain().getAllByRole('heading', { level: 2 }).map((h) => h.textContent)).toEqual(['Công tắc / Ổ cắm', 'Đèn', 'Thiết bị khác']);
    expect(screen.getByText('2 thiết bị')).toBeInTheDocument();
    expect(card('Đèn bàn')).toHaveTextContent('Lab · Đèn');
    expect(card('Ổ cắm')).toHaveTextContent('Góc robot · Ổ cắm');
    expect(card('Cảm biến')).toHaveTextContent('Chưa xếp nhóm · Cảm biến');
    expect(card('Đèn bàn').querySelector('[data-icon="bulb"]')).not.toBeNull();
    expect(card('Ổ cắm').querySelector('[data-icon="plug"]')).not.toBeNull();
  });

  it('AC4: one switch per device, one per channel from two up, none without power', async () => {
    await listed([sensor, lamp, gang]);
    await screen.findByRole('article', { name: 'Đèn bàn' });
    expect(within(card('Đèn bàn')).getByRole('switch', { name: 'Đèn bàn' })).toBeChecked();
    expect(within(card('Công tắc 2 kênh')).getAllByRole('switch').map((s) => s.getAttribute('aria-label'))).toEqual([
      'Công tắc 2 kênh · Đèn bảng',
      'Công tắc 2 kênh · Quạt',
    ]);
    expect(card('Công tắc 2 kênh')).toHaveClass('te-dev-multi');
    expect(card('Đèn bàn')).not.toHaveClass('te-dev-multi');
    expect(within(card('Cảm biến')).queryByRole('switch')).toBeNull();
    expect(card('Cảm biến')).not.toHaveTextContent(/Bật|Tắt|Chưa rõ/);
  });

  it('AC4: a chip shows its group only', async () => {
    await listed([sensor, lamp, plug]);
    await screen.findByRole('article', { name: 'Đèn bàn' });
    await userEvent.click(screen.getByRole('radio', { name: 'Góc robot' }));
    expect(inMain().getAllByRole('article').map((a) => a.getAttribute('aria-label'))).toEqual(['Ổ cắm']);
    await userEvent.click(screen.getByRole('radio', { name: 'Chưa xếp nhóm' }));
    expect(inMain().getAllByRole('article').map((a) => a.getAttribute('aria-label'))).toEqual(['Cảm biến']);
    await userEvent.click(screen.getByRole('radio', { name: 'Tất cả' }));
    expect(inMain().getAllByRole('article')).toHaveLength(3);
  });

  it('AC4: an unknown state says so, sits off, and a press asks for on', async () => {
    await listed([{ ...lamp, power: 'unknown', channels: [{ element: 1, label: '', power: 'unknown' }] }]);
    await screen.findByText('Chưa rõ trạng thái');
    const toggle = screen.getByRole('switch', { name: 'Đèn bàn' });
    expect(toggle).not.toBeChecked();
    await userEvent.click(toggle);
    expect(called('devices_control')[0].args).toEqual({ id: 'l1', element: 1, on: true });
  });

  it.each(['refused', 'not_found', 'unavailable'])(
    'AC5: "%s" puts the switch back and offers "Thử lại" in that card only',
    async (code) => {
      let works = false;
      handlers.set('devices_control', () => {
        if (!works) throw code;
      });
      await listed([lamp, gang]);
      const fan = await screen.findByRole('switch', { name: 'Công tắc 2 kênh · Quạt' });
      await userEvent.click(fan);
      expect(fan).not.toBeChecked();
      expect(fan).toBeEnabled();
      expect(card('Công tắc 2 kênh')).toHaveTextContent('Không phản hồi');
      expect(card('Đèn bàn')).not.toHaveTextContent('Không phản hồi');
      expect(screen.getByRole('switch', { name: 'Đèn bàn' })).toBeEnabled();
      works = true;
      await userEvent.click(within(card('Công tắc 2 kênh')).getByRole('button', { name: 'Thử lại' }));
      expect(called('devices_control').map((c) => c.args)).toEqual([
        { id: 's2', element: 2, on: true },
        { id: 's2', element: 2, on: true },
      ]);
      expect(screen.queryByText('Không phản hồi')).toBeNull();
    },
  );

  it('an offline device says so, with why, and cannot be switched; unknown says nothing', async () => {
    await listed([
      { ...lamp, online: false },
      { ...gang, online: false },
      { ...plug, online: null },
    ]);
    await screen.findByRole('article', { name: 'Đèn bàn' });
    for (const name of ['Đèn bàn', 'Công tắc 2 kênh']) {
      expect(card(name)).toHaveTextContent('Ngoại tuyến');
      expect(card(name)).toHaveTextContent('Kiểm tra nguồn điện của thiết bị.');
      for (const s of within(card(name)).getAllByRole('switch')) expect(s).toBeDisabled();
    }
    expect(card('Ổ cắm')).not.toHaveTextContent(/Ngoại tuyến|Trực tuyến/);
    expect(within(card('Ổ cắm')).getByRole('switch')).toBeEnabled();
  });

  it('a value remembered for an offline device is neither shown on its switch nor counted', async () => {
    await listed([{ ...lamp, online: false }, gang]);
    expect(await screen.findByRole('switch', { name: 'Đèn bàn' })).not.toBeChecked();
    const counts = screen.getByRole('region', { name: 'Thiết bị thông minh' });
    expect(Array.from(counts.querySelectorAll('.te-metric')).map((m) => m.textContent)).toEqual([
      'Thiết bị2',
      'Nhóm1',
      'Đang bật1',
      'Đang tắt0',
    ]);
    await userEvent.click(screen.getByRole('button', { name: 'Trang chủ' }));
    expect(screen.getByRole('button', { name: /2 thiết bị · 1 đang bật/ })).toBeInTheDocument();
  });

  // PO, build A2: "bản này nó lock nút không cho bấm làm đợi mãi không thao tác được".
  describe('pressing a switch never locks anything', () => {
    const off = { ...lamp, power: 'off', channels: [{ element: 1, label: '', power: 'off', confirmed: true }] };
    const on = { ...lamp, power: 'on', channels: [{ element: 1, label: '', power: 'on', confirmed: true }] };
    const never = () => new Promise<never>(() => undefined);
    const lampSwitch = () => screen.getByRole('switch', { name: 'Đèn bàn' });
    const sent = () => called('devices_control').map((c) => c.args.on);
    const later = (ms: number) => act(() => vi.advanceTimersByTimeAsync(ms));
    const shown = async (devices: () => unknown[]) => {
      vi.useFakeTimers({ shouldAdvanceTime: true });
      await listed(() => ({ devices: devices() }));
      await screen.findByRole('article', { name: 'Đèn bàn' });
    };

    it('moves at once, stays pressable, and the latest press wins', async () => {
      let failFirst: (code: string) => void = () => undefined;
      handlers.set('devices_control', () =>
        sent().length === 1 ? new Promise<void>((_, reject) => (failFirst = reject)) : never(),
      );
      await shown(() => [off]);
      await userEvent.click(lampSwitch());
      expect(lampSwitch()).toBeChecked();
      expect(lampSwitch()).toBeEnabled();
      expect(card('Đèn bàn')).toHaveTextContent('Đang gửi…');
      await userEvent.click(lampSwitch());
      expect(lampSwitch()).not.toBeChecked();
      expect(sent()).toEqual([true, false]);
      // The answer of the replaced command says nothing any more.
      await act(async () => failFirst('unavailable'));
      expect(card('Đèn bàn')).toHaveTextContent('Đang gửi…');
      expect(card('Đèn bàn')).not.toHaveTextContent(/Không phản hồi|Chưa xác nhận/);
      expect(lampSwitch()).not.toBeChecked();
    });

    it('holds each channel and each device on its own', async () => {
      handlers.set('devices_control', never);
      await shown(() => [off, gang]);
      await userEvent.click(screen.getByRole('switch', { name: 'Công tắc 2 kênh · Đèn bảng' }));
      await userEvent.click(screen.getByRole('switch', { name: 'Công tắc 2 kênh · Quạt' }));
      await userEvent.click(lampSwitch());
      expect(called('devices_control')).toHaveLength(3);
      for (const toggle of screen.getAllByRole('switch')) expect(toggle).toBeEnabled();
      expect(screen.getByRole('switch', { name: 'Công tắc 2 kênh · Đèn bảng' })).not.toBeChecked();
      expect(screen.getByRole('switch', { name: 'Công tắc 2 kênh · Quạt' })).toBeChecked();
    });

    it('after 3 s says "Chưa xác nhận", keeps the position and can be pressed', async () => {
      handlers.set('devices_control', never);
      await shown(() => [off]);
      await userEvent.click(lampSwitch());
      await later(2900);
      expect(card('Đèn bàn')).toHaveTextContent('Đang gửi…');
      await later(200);
      expect(card('Đèn bàn')).toHaveTextContent('Chưa xác nhận');
      expect(card('Đèn bàn')).not.toHaveTextContent(/Đang gửi|Không phản hồi/);
      expect(card('Đèn bàn').querySelector('.te-dev-status-bad')).toBeNull();
      // The list still has the old value: no jumping back while the service is still asking.
      await later(5000);
      expect(lampSwitch()).toBeChecked();
      expect(lampSwitch()).toBeEnabled();
    });

    it('when the service gives up, the next read puts the switch where the device is', async () => {
      handlers.set('devices_control', () => {
        throw 'no_answer';
      });
      await shown(() => [off]);
      await userEvent.click(lampSwitch());
      await later(2000);
      expect(lampSwitch()).not.toBeChecked();
      expect(lampSwitch()).toBeEnabled();
      expect(card('Đèn bàn')).toHaveTextContent('Chưa xác nhận');
      expect(within(card('Đèn bàn')).queryByRole('button', { name: 'Thử lại' })).toBeNull();
    });

    it('a list that only repeats what was asked is not a confirmation: not left "Bật"', async () => {
      let poisoned = false;
      handlers.set('devices_control', () => {
        poisoned = true;
        throw 'no_answer';
      });
      // An older store: the asked value, with nothing saying the device reported it.
      await shown(() => [poisoned ? { ...on, channels: [{ element: 1, label: '', power: 'on' }] } : off]);
      await userEvent.click(lampSwitch());
      await later(6000);
      expect(lampSwitch()).not.toBeChecked();
      expect(card('Đèn bàn')).toHaveTextContent('Chưa xác nhận');
    });

    it('a report that comes late corrects the switch and ends the mark', async () => {
      let now = off;
      handlers.set('devices_control', () => {
        throw 'no_answer';
      });
      await shown(() => [now]);
      await userEvent.click(lampSwitch());
      await later(2000);
      expect(lampSwitch()).not.toBeChecked();
      now = on;
      await later(2000);
      expect(lampSwitch()).toBeChecked();
      expect(card('Đèn bàn')).not.toHaveTextContent('Chưa xác nhận');
    });

    it('a report while the command is still out ends the waiting', async () => {
      let now = off;
      handlers.set('devices_control', never);
      await shown(() => [now]);
      await userEvent.click(lampSwitch());
      now = on;
      await later(2000);
      expect(card('Đèn bàn')).not.toHaveTextContent(/Đang gửi|Chưa xác nhận/);
      expect(lampSwitch()).toBeChecked();
    });

    it('counts only what is confirmed', async () => {
      handlers.set('devices_control', never);
      await shown(() => [off, { ...plug, power: 'on', channels: [{ element: 1, label: '', power: 'on', confirmed: false }] }]);
      await userEvent.click(lampSwitch());
      const counts = screen.getByRole('region', { name: 'Thiết bị thông minh' });
      expect(Array.from(counts.querySelectorAll('.te-metric')).map((m) => m.textContent).slice(2)).toEqual([
        'Đang bật0',
        'Đang tắt1',
      ]);
    });

    it('a service told it is too fast is asked once more', async () => {
      handlers.set('devices_control', () => {
        throw 'busy';
      });
      await shown(() => [off]);
      await userEvent.click(lampSwitch());
      await later(1100);
      expect(sent()).toEqual([true, true]);
      await later(1100);
      expect(sent()).toHaveLength(2);
      expect(card('Đèn bàn')).toHaveTextContent('Không phản hồi');
      expect(lampSwitch()).toBeEnabled();
    });
  });

  describe('a device that has not reported since the location was opened', () => {
    const unknownChannel = (element: number, label: string) => ({ element, label, power: 'unknown' });
    const asking = { ...lamp, power: 'unknown', channels: [unknownChannel(1, '')], reported: false, pending: true };
    const silent = { ...gang, power: 'unknown', channels: [unknownChannel(1, 'Nút 1'), unknownChannel(2, 'Nút 2')], reported: false, pending: false };

    it('says it is asking, then that it does not know; its switch is neither way and still works', async () => {
      await listed([asking, silent]);
      await screen.findByRole('article', { name: 'Đèn bàn' });
      expect(card('Đèn bàn')).toHaveTextContent('Đang lấy trạng thái…');
      expect(card('Công tắc 2 kênh')).toHaveTextContent('Chưa rõ trạng thái');
      expect(card('Công tắc 2 kênh')).not.toHaveTextContent(/Tắt|Đang lấy/);
      for (const toggle of screen.getAllByRole('switch')) {
        expect(toggle).toHaveAttribute('data-unknown');
        expect(toggle).toBeEnabled();
      }
      await userEvent.click(screen.getByRole('switch', { name: 'Đèn bàn' }));
      expect(called('devices_control')[0].args).toEqual({ id: 'l1', element: 1, on: true });
    });

    it('is counted neither as on nor as off', async () => {
      await listed([asking, silent]);
      await screen.findByRole('article', { name: 'Đèn bàn' });
      const counts = screen.getByRole('region', { name: 'Thiết bị thông minh' });
      expect(Array.from(counts.querySelectorAll('.te-metric')).map((m) => m.textContent)).toEqual([
        'Thiết bị2',
        'Nhóm1',
        'Đang bật0',
        'Đang tắt0',
      ]);
    });

    it('"Làm mới" has the devices asked again before the list is read', async () => {
      await listed([silent]);
      await screen.findByRole('article', { name: 'Công tắc 2 kênh' });
      const asked = called('devices_refresh').length;
      const reads = called('devices_list').length;
      await userEvent.click(screen.getByRole('button', { name: 'Làm mới' }));
      expect(called('devices_refresh')).toHaveLength(asked + 1);
      expect(called('devices_list').length).toBeGreaterThan(reads);
    });
  });

  // Service policy `delivered_if_online`: taken as done without the device saying so.
  it('marks a value the device has not confirmed, on the device or the channel', async () => {
    await listed([
      { ...lamp, channels: [{ element: 1, label: '', power: 'on', confirmed: false }] },
      { ...gang, channels: [{ ...gang.channels[0], confirmed: true }, { ...gang.channels[1], confirmed: false }] },
      plug,
    ]);
    await screen.findByRole('article', { name: 'Đèn bàn' });
    expect(card('Đèn bàn')).toHaveTextContent('Bậtchưa xác nhận');
    const rows = within(card('Công tắc 2 kênh')).getAllByRole('listitem').map((li) => li.textContent);
    expect(rows).toEqual(['Đèn bảngBật', 'QuạtTắtchưa xác nhận']);
    expect(card('Ổ cắm')).not.toHaveTextContent('chưa xác nhận');
  });

  // A press on the switch itself must show on the computer at once.
  it('reads at least every 2 seconds on the Devices screen, every 5 on the home page', async () => {
    vi.useFakeTimers({ shouldAdvanceTime: true });
    try {
      await listed([lamp]);
      await screen.findByRole('article', { name: 'Đèn bàn' });
      for (let i = 0; i < 3; i += 1) {
        const before = called('devices_list').length;
        await act(() => vi.advanceTimersByTimeAsync(2000));
        expect(called('devices_list').length).toBeGreaterThan(before);
      }
      await userEvent.click(screen.getByRole('button', { name: 'Trang chủ' }));
      await act(() => vi.advanceTimersByTimeAsync(POLL_MS));
      const home = called('devices_list').length;
      await act(() => vi.advanceTimersByTimeAsync(POLL_MS * 4));
      expect(called('devices_list').length - home).toBeGreaterThanOrEqual(3);
      expect(called('devices_list').length - home).toBeLessThanOrEqual(4);
    } finally {
      vi.useRealTimers();
    }
  });

  it('has the devices asked again each time the Devices screen is entered', async () => {
    await listed([lamp]);
    await screen.findByRole('article', { name: 'Đèn bàn' });
    expect(called('devices_refresh')).toHaveLength(1);
    await userEvent.click(screen.getByRole('button', { name: 'Trang chủ' }));
    expect(called('devices_refresh')).toHaveLength(1);
    await openDevices();
    expect(called('devices_refresh')).toHaveLength(2);
    // Back from the programming window to the same screen is entering it again.
    await act(async () => emit('shell://home-visible', false));
    await act(async () => emit('shell://home-visible', true));
    expect(called('devices_refresh')).toHaveLength(3);
  });

  it('AC6: nothing is made up: no "offline", no hub card, no location without a name', async () => {
    await listed([{ ...lamp, room: null }]);
    await screen.findByRole('article', { name: 'Đèn bàn' });
    // No group at all: there is nothing to filter by.
    expect(inMain().queryAllByRole('radio')).toHaveLength(0);
    for (const gone of ['Ngoại tuyến', 'Đã kết nối', 'Bộ điều khiển trung tâm']) expect(screen.queryByText(gone)).toBeNull();
    expect(screen.queryByRole('button', { name: /^Địa điểm/ })).toBeNull();
  });

  it('AC7: the location by name, not pressable with an older service, and the counts only on this screen', async () => {
    await listed(() => ({ devices: [lamp, plug, gang, sensor], location: 'Phòng STEM' }));
    const place = await screen.findByRole('button', { name: 'Địa điểm: Phòng STEM' });
    expect(place).toBeDisabled();
    const counts = screen.getByRole('region', { name: 'Thiết bị thông minh' });
    expect(Array.from(counts.querySelectorAll('.te-metric')).map((m) => m.textContent)).toEqual([
      'Thiết bị4',
      'Nhóm2',
      'Đang bật2',
      'Đang tắt1',
    ]);
    await userEvent.click(screen.getByRole('button', { name: 'Trang chủ' }));
    expect(screen.queryByRole('region', { name: 'Thiết bị thông minh' })).toBeNull();
    expect(screen.queryByRole('button', { name: /^Địa điểm/ })).toBeNull();
  });

  it('reads again and again on the Devices screen and at home, not on another screen', async () => {
    vi.useFakeTimers({ shouldAdvanceTime: true });
    try {
      await listed([lamp]);
      await screen.findByRole('article', { name: 'Đèn bàn' });
      const reads = called('devices_list').length;
      await act(() => vi.advanceTimersByTimeAsync(DEVICES_POLL_MS));
      await act(() => vi.advanceTimersByTimeAsync(DEVICES_POLL_MS));
      expect(called('devices_list').length).toBe(reads + 2);
      await userEvent.click(screen.getByRole('button', { name: 'Trang chủ' }));
      const home = called('devices_list').length;
      await act(() => vi.advanceTimersByTimeAsync(POLL_MS));
      expect(called('devices_list').length).toBeGreaterThan(home);
      await userEvent.click(screen.getByRole('button', { name: 'Tài khoản' }));
      const after = called('devices_list').length;
      await act(() => vi.advanceTimersByTimeAsync(POLL_MS * 4));
      expect(called('devices_list').length).toBe(after);
    } finally {
      vi.useRealTimers();
    }
  });

  it('keeps the list through a missed read or two, gives up at the third, and at once for another account', async () => {
    vi.useFakeTimers({ shouldAdvanceTime: true });
    try {
      let code: string | null = null;
      await listed(() => {
        if (code) throw code;
        return { devices: [lamp] };
      });
      await screen.findByRole('article', { name: 'Đèn bàn' });
      code = 'unavailable';
      await act(() => vi.advanceTimersByTimeAsync(POLL_MS));
      await act(() => vi.advanceTimersByTimeAsync(POLL_MS));
      expect(card('Đèn bàn')).toBeInTheDocument();
      await act(() => vi.advanceTimersByTimeAsync(POLL_MS));
      expect(screen.getByRole('alert')).toHaveTextContent('Chưa kết nối được thiết bị');
      code = null;
      await act(() => vi.advanceTimersByTimeAsync(POLL_MS));
      expect(card('Đèn bàn')).toBeInTheDocument();
      code = 'not_signed_in';
      await act(() => vi.advanceTimersByTimeAsync(POLL_MS));
      expect(screen.queryByRole('article')).toBeNull();
    } finally {
      vi.useRealTimers();
    }
  });

  it('forgets the list when the service stops holding the account', async () => {
    await listed([lamp]);
    await screen.findByRole('article', { name: 'Đèn bàn' });
    await act(async () => emit('devices://changed', { ...ready, signingIn: true }));
    expect(screen.queryByRole('article')).toBeNull();
    expect(screen.queryByRole('region', { name: 'Thiết bị thông minh' })).toBeNull();
    expect(screen.getByText('Đang kết nối thiết bị…')).toBeInTheDocument();
  });

  it('F59: on screen it is read every 5 s also while the ThingBlock window is open', async () => {
    let fail = true;
    handlers.set('editor_is_open', () => true);
    vi.useFakeTimers({ shouldAdvanceTime: true });
    try {
      await listed(() => {
        if (fail) throw 'not_signed_in';
        return { devices: [lamp] };
      });
      await screen.findByText('Chưa kết nối được thiết bị');
      fail = false;
      await act(() => vi.advanceTimersByTimeAsync(POLL_MS));
      // The error screen heals by itself.
      expect(screen.getByRole('article', { name: 'Đèn bàn' })).toBeInTheDocument();
      // The programming window in front, this one hidden: nothing is read.
      await act(async () => emit('shell://home-visible', false));
      const hidden = called('devices_list').length;
      await act(() => vi.advanceTimersByTimeAsync(POLL_MS * 4));
      expect(called('devices_list').length).toBe(hidden);
      // Back on the home window, the editor still open: read at once, then again and again.
      await act(async () => emit('shell://home-visible', true));
      expect(called('devices_list').length).toBe(hidden + 1);
      await act(() => vi.advanceTimersByTimeAsync(DEVICES_POLL_MS));
      expect(called('devices_list').length).toBe(hidden + 2);
    } finally {
      vi.useRealTimers();
    }
  });

  it.each([
    ['a little later', false],
    ['after a read that fails', true],
  ])('F60: the state that arrives %s is waited for; the switch does not jump back', async (_, fails) => {
    // Reads since the command; `null` before it.
    let since: number | null = null;
    const off = { ...lamp, power: 'off', channels: [{ element: 1, label: '', power: 'off' }] };
    handlers.set('devices_control', () => void (since = 0));
    await listed(() => {
      if (since === null) return { devices: [lamp] };
      since += 1;
      if (since === 1) {
        if (fails) throw 'unavailable';
        return { devices: [lamp] };
      }
      return { devices: [off] };
    });
    const toggle = await screen.findByRole('switch', { name: 'Đèn bàn' });
    vi.useFakeTimers({ shouldAdvanceTime: true });
    try {
      await act(async () => toggle.click());
      // The list still says "on": the card keeps what was asked, and says it is on its way.
      expect(toggle).not.toBeChecked();
      expect(toggle).toBeEnabled();
      expect(card('Đèn bàn')).toHaveTextContent('Đang gửi…');
      await act(() => vi.advanceTimersByTimeAsync(3000));
      expect(toggle).toBeEnabled();
      expect(toggle).not.toBeChecked();
      expect(card('Đèn bàn')).toHaveTextContent('Tắt');
      expect(called('devices_control')).toHaveLength(1);
    } finally {
      vi.useRealTimers();
    }
  });

  it('F60: a state that never follows is shown as read after about 5 s; nothing is sent again', async () => {
    await listed([lamp]);
    const toggle = await screen.findByRole('switch', { name: 'Đèn bàn' });
    vi.useFakeTimers({ shouldAdvanceTime: true });
    try {
      await act(async () => toggle.click());
      await act(() => vi.advanceTimersByTimeAsync(4000));
      expect(toggle).toBeEnabled();
      await act(() => vi.advanceTimersByTimeAsync(1500));
      expect(toggle).toBeEnabled();
      expect(toggle).toBeChecked();
      expect(card('Đèn bàn')).toHaveTextContent('Bật');
      expect(called('devices_control')).toHaveLength(1);
    } finally {
      vi.useRealTimers();
    }
  });

  it('F60: the waiting stops when the window goes', async () => {
    const view = await listed([lamp]);
    const toggle = await screen.findByRole('switch', { name: 'Đèn bàn' });
    vi.useFakeTimers({ shouldAdvanceTime: true });
    try {
      await act(async () => toggle.click());
      view.unmount();
      const reads = called('devices_list').length;
      await act(() => vi.advanceTimersByTimeAsync(10_000));
      expect(called('devices_list').length).toBe(reads);
    } finally {
      vi.useRealTimers();
    }
  });

  it('F62: curtain, air conditioner and TV are "Khác"; fan, sensor and button keep their names', async () => {
    const of = (kind: string) => ({ ...sensor, id: kind, name: kind, kind });
    await listed(['curtain', 'ac', 'tv', 'fan', 'button', 'sensor'].map(of));
    await screen.findByRole('article', { name: 'curtain' });
    for (const [kind, name] of Object.entries({ curtain: 'Khác', ac: 'Khác', tv: 'Khác', fan: 'Quạt', button: 'Nút bấm', sensor: 'Cảm biến' }))
      expect(card(kind)).toHaveTextContent(`Chưa xếp nhóm · ${name}`);
  });

  it('"Làm mới" reads the state and the list again, and the sidebar goes home', async () => {
    await listed([lamp]);
    await screen.findByRole('article', { name: 'Đèn bàn' });
    const reads = called('devices_list').length;
    const states = called('devices_state').length;
    await userEvent.click(screen.getByRole('button', { name: 'Làm mới' }));
    expect(called('devices_list').length).toBe(reads + 1);
    expect(called('devices_state').length).toBeGreaterThan(states);
    await userEvent.keyboard('{Escape}');
    expect(atHome()).toBeInTheDocument();
  });

  it('loading says so; an empty location offers to add a device', async () => {
    const { unmount } = await listed(() => new Promise(() => undefined));
    expect(await screen.findByText('Đang tải thiết bị…')).toBeInTheDocument();
    expect(document.querySelector('[aria-busy="true"]')).not.toBeNull();
    expect(screen.queryByText(/Đang kết nối/)).toBeNull();
    unmount();
    await listed(() => ({ devices: [], location: 'Phòng STEM' }));
    expect(await screen.findByText('Chưa có thiết bị')).toBeInTheDocument();
    expect(within(screen.getByRole('main')).getByRole('button', { name: 'Thêm thiết bị' })).toBeInTheDocument();
    expect(screen.queryByRole('button', { name: 'Làm mới' })).toBeNull();
    // The location beside the title, and the way to add one.
    expect(inMain().getAllByRole('button').map((b) => b.getAttribute('aria-label') ?? b.textContent)).toEqual([
      'Địa điểm: Phòng STEM',
      'Thêm thiết bị',
    ]);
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

  it('names the groups once each, in order of appearance, ungrouped left out', () => {
    const d = (id: string, room: string | null) => ({ id, name: id, kind: '', room, power: 'on' as const });
    expect(roomsOf([d('a', null), d('b', 'R2'), d('c', 'R1'), d('e', 'R2')])).toEqual(['R2', 'R1']);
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
    expect(await screen.findByText('Đang tải thiết bị…')).toBeInTheDocument();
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
    expect(screen.queryByText('Thiết bị thông minh')).toBeNull();
  });

  it('no open location is not an empty list, and not a sign-in problem', async () => {
    setup();
    handlers.set('devices_state', () => ready);
    handlers.set('devices_list', () => {
      throw 'no_location';
    });
    await press();
    expect(await screen.findByText('Chưa mở được địa điểm')).toBeInTheDocument();
    expect(screen.queryByText('Chưa có thiết bị')).toBeNull();
    expect(screen.queryByText('Chưa kết nối được thiết bị')).toBeNull();
    expect(screen.queryByRole('alertdialog')).toBeNull();
  });
});

// An account with more than one location (T-447). The first case is the one that happened: "Test"
// holds a central controller, a light and a four-button switch, "Tt1" holds nothing.
import { act, render, screen, within } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import { describe, expect, it, vi } from 'vitest';

import { App } from './App';
import { called, emit, handlers } from './test/tauriMock';
import { POLL_MS } from './useClassDevices';

const channel = (element: number, label: string, power = 'off') => ({ element, label, power });
const neo = { id: 'gw', name: 'Neo One-2', kind: 'gateway', room: null, power: 'unknown', channels: [], capabilities: [] };
const at20 = { id: 'at20', name: 'Đèn âm trần AT20', kind: 'light', room: null, power: 'on', channels: [channel(1, '', 'on')], capabilities: ['power'] };
const athena = {
  id: 'athena',
  name: 'Công tắc Athena',
  kind: 'switch',
  room: null,
  power: 'on',
  channels: [channel(1, 'Nút 1', 'on'), channel(2, 'Nút 2'), channel(3, 'Nút 3'), channel(4, 'Nút 4')],
  capabilities: ['power'],
};
const locations = [
  { id: 'h-test', name: 'Test', deviceCount: 3 },
  { id: 'h-tt1', name: 'Tt1', deviceCount: 0 },
];
const DEVICES: Record<string, unknown[]> = { 'h-test': [neo, at20, athena], 'h-tt1': [] };
const answer = (id: string | null) => ({
  devices: id ? DEVICES[id] : [],
  location: locations.find((l) => l.id === id)?.name ?? null,
  locationId: id,
  locations,
});

const ready = { state: 'ready', signedIn: true, thingeduState: 'active', profile: 'test' } as const;
const adult = { state: 'signed_in', kind: 'adult', displayName: 'Cô Lan', remembered: true };

/** The shell with a device service that keeps the chosen location, as the real one does. */
function shell(start: string | null, list?: () => unknown) {
  const service = { open: start };
  handlers.set('shell_capabilities', () => ({ devices: true, notebook: true, pair: 'test' }));
  handlers.set('identity_state', () => adult);
  handlers.set('devices_state', () => ready);
  handlers.set('devices_list', list ?? (() => answer(service.open)));
  handlers.set('devices_set_location', ({ id }) => {
    service.open = id as string;
  });
  return service;
}

const sidebar = () => screen.getByRole('complementary');
const main = () => within(screen.getByRole('main'));
const openDevices = async () =>
  userEvent.click(await within(await screen.findByRole('complementary')).findByRole('button', { name: 'Thiết bị thông minh' }));
const show = async (start: string | null, list?: () => unknown) => {
  const service = shell(start, list);
  render(<App />);
  await openDevices();
  return service;
};
/** The button beside the screen's title that names the location being looked at. */
const place = (name: string) => within(screen.getByRole('main')).findByRole('button', { name: `Địa điểm: ${name}` });
const choose = async (option: RegExp) => userEvent.click(screen.getByRole('menuitemradio', { name: option }));

describe('an account with two locations', () => {
  it('names the location beside the title, in that one place only, and shows all three devices', async () => {
    await show('h-test');
    const button = await place('Test');
    expect(button).toBeEnabled();
    expect(button).toHaveTextContent('TestĐổi');
    expect(main().getByRole('heading', { level: 1 }).parentElement).toContainElement(button);
    expect(screen.getAllByRole('button', { name: /Địa điểm/ })).toHaveLength(1);
    expect(await screen.findByRole('article', { name: 'Neo One-2' })).toBeInTheDocument();
    expect(main().getAllByRole('article')).toHaveLength(3);
  });

  it('the central controller has its own group, no switch and nothing to program', async () => {
    await show('h-test');
    const card = await screen.findByRole('article', { name: 'Neo One-2' });
    expect(main().getAllByRole('heading', { level: 2 }).map((h) => h.textContent)).toEqual([
      'Công tắc / Ổ cắm',
      'Đèn',
      'Bộ điều khiển trung tâm',
    ]);
    expect(card).toHaveTextContent('Chưa xếp nhóm · Bộ điều khiển');
    expect(within(card).queryByRole('switch')).toBeNull();
    // Its name and its menu only.
    expect(within(card).getAllByRole('button').map((b) => b.getAttribute('aria-label'))).toEqual([
      'Chi tiết Neo One-2',
      'Tuỳ chọn Neo One-2',
    ]);
    // Nothing says whether it is online, so the card does not.
    expect(card).not.toHaveTextContent(/Đã kết nối|Ngoại tuyến|Chưa rõ/);
  });

  it('a four-button switch has four switches', async () => {
    await show('h-test');
    const card = await screen.findByRole('article', { name: 'Công tắc Athena' });
    expect(within(card).getAllByRole('switch')).toHaveLength(4);
  });

  it('a kind the service does not know is listed as "Khác", without a switch', async () => {
    await show('h-test', () => ({ ...answer('h-test'), devices: [{ ...neo, id: 'x', name: 'Lạ', kind: 'other' }] }));
    const card = await screen.findByRole('article', { name: 'Lạ' });
    expect(card).toHaveTextContent('Chưa xếp nhóm · Khác');
    expect(within(card).queryByRole('switch')).toBeNull();
  });

  it('the sidebar group has the devices entry only: no location, no heading that repeats it', async () => {
    await show('h-test');
    await place('Test');
    const group = within(sidebar()).getByRole('navigation', { name: 'Thiết bị thông minh' });
    expect(within(group).queryByRole('heading', { hidden: true })).toBeNull();
    expect(within(group).getAllByRole('button').map((b) => b.textContent)).toEqual(['Thiết bị thông minh']);
    expect(screen.queryByText('Lớp học')).toBeNull();
  });

  it('lists every location with its number of devices and marks the one on screen', async () => {
    await show('h-test');
    await userEvent.click(await place('Test'));
    expect(screen.getByRole('menu')).toHaveTextContent(/^Chọn địa điểm/);
    const items = screen.getAllByRole('menuitemradio');
    expect(items.map((i) => [i.textContent, i.getAttribute('aria-checked')])).toEqual([
      ['Test3 thiết bị', 'true'],
      ['Tt10 thiết bị', 'false'],
    ]);
  });

  it('switches at once, reads the list again, and can switch back', async () => {
    await show('h-test');
    await screen.findByRole('article', { name: 'Neo One-2' });
    await userEvent.click(await place('Test'));
    await choose(/Tt1/);
    expect(called('devices_set_location').map((c) => c.args)).toEqual([{ id: 'h-tt1' }]);
    expect(await place('Tt1')).toBeInTheDocument();
    expect(screen.queryByRole('article')).toBeNull();
    await userEvent.click(await place('Tt1'));
    await choose(/Test/);
    expect(await screen.findByRole('article', { name: 'Neo One-2' })).toBeInTheDocument();
  });

  it('choosing the one already on screen sends nothing', async () => {
    await show('h-test');
    await userEvent.click(await place('Test'));
    await choose(/Test/);
    expect(called('devices_set_location')).toHaveLength(0);
  });

  it('shows what the service has open when the app is opened again: the choice is kept', async () => {
    await show('h-tt1');
    expect(await place('Tt1')).toBeInTheDocument();
    expect(called('devices_set_location')).toHaveLength(0);
  });

  it('an empty location points at the one with devices: one line and a button', async () => {
    await show('h-tt1');
    expect(await screen.findByText('Test có 3 thiết bị')).toBeInTheDocument();
    expect(screen.queryByText('Chưa có thiết bị')).toBeNull();
    expect(within(screen.getByRole('main')).queryByRole('button', { name: 'Thêm thiết bị' })).toBeNull();
    await userEvent.click(main().getByRole('button', { name: 'Chuyển sang Test' }));
    expect(called('devices_set_location').map((c) => c.args)).toEqual([{ id: 'h-test' }]);
    expect(await screen.findByRole('article', { name: 'Neo One-2' })).toBeInTheDocument();
  });

  it('a switch that is refused says so and keeps the location on screen', async () => {
    await show('h-test');
    await screen.findByRole('article', { name: 'Neo One-2' });
    handlers.set('devices_set_location', () => {
      throw 'unavailable';
    });
    await userEvent.click(await place('Test'));
    await choose(/Tt1/);
    expect(await screen.findByText('Chưa đổi được địa điểm')).toBeInTheDocument();
    expect(await place('Test')).toBeInTheDocument();
    expect(await screen.findByRole('article', { name: 'Neo One-2' })).toBeInTheDocument();
  });

  it('the home strip names the location and counts its devices', async () => {
    shell('h-test');
    render(<App />);
    expect(await screen.findByText('Test · 3 thiết bị · 2 đang bật')).toBeInTheDocument();
  });

  it('the home strip reads again after a sign-in that had no devices yet', async () => {
    vi.useFakeTimers({ shouldAdvanceTime: true });
    try {
      let synced = false;
      shell('h-test', () => (synced ? answer('h-test') : { ...answer('h-test'), devices: [] }));
      render(<App />);
      expect(await screen.findByText('Test · 0 thiết bị · 0 đang bật')).toBeInTheDocument();
      synced = true;
      await act(() => vi.advanceTimersByTimeAsync(POLL_MS));
      expect(screen.getByText('Test · 3 thiết bị · 2 đang bật')).toBeInTheDocument();
    } finally {
      vi.useRealTimers();
    }
  });

  it('a student sees no location and cannot switch', async () => {
    shell('h-test');
    handlers.set('identity_state', () => ({ ...adult, kind: 'student' }));
    render(<App />);
    await screen.findByRole('complementary');
    expect(screen.queryByRole('button', { name: /Địa điểm/ })).toBeNull();
    expect(called('devices_list')).toHaveLength(0);
  });

  it('the location of the previous account is gone when the service changes hands', async () => {
    await show('h-test');
    await place('Test');
    await act(async () => emit('devices://changed', { ...ready, signingIn: true }));
    expect(screen.queryByRole('button', { name: /Địa điểm/ })).toBeNull();
  });
});

describe('locations whose number of devices is not known', () => {
  const unknown = [
    { id: 'h-test', name: 'Test', deviceCount: null },
    { id: 'h-tt1', name: 'Tt1', deviceCount: 0 },
  ];
  const list = () => ({ devices: [], location: 'Tt1', locationId: 'h-tt1', locations: unknown });

  it('offers to look there without saying there are devices', async () => {
    await show('h-tt1', list);
    expect(await screen.findByRole('button', { name: 'Xem Test' })).toBeInTheDocument();
    expect(screen.getByRole('heading', { name: 'Chưa có thiết bị' })).toBeInTheDocument();
    expect(screen.queryByText(/Test có/)).toBeNull();
  });

  it('lists the name without a number', async () => {
    await show('h-tt1', list);
    await userEvent.click(await place('Tt1'));
    expect(screen.getByRole('menuitemradio', { name: 'Test' })).toBeInTheDocument();
    expect(screen.getByRole('menuitemradio', { name: /Tt1.*0 thiết bị/ })).toBeInTheDocument();
  });

  it('prefers a location known to have devices', async () => {
    await show('h-tt1', () => ({ ...list(), locations: [...unknown, { id: 'h-b', name: 'B', deviceCount: 2 }] }));
    expect(await screen.findByRole('button', { name: 'Chuyển sang B' })).toBeInTheDocument();
  });
});

describe('a location that is not open', () => {
  it('is not "no devices": it says so and offers the locations', async () => {
    await show(null);
    expect(await screen.findByRole('heading', { name: 'Chưa mở được địa điểm' })).toBeInTheDocument();
    expect(screen.queryByText('Chưa có thiết bị')).toBeNull();
    await userEvent.click(main().getByRole('button', { name: 'Chọn địa điểm' }));
    await choose(/Test/);
    expect(await screen.findByRole('article', { name: 'Neo One-2' })).toBeInTheDocument();
  });

  it('the home strip says it without a number; the sidebar offers no location', async () => {
    shell(null);
    render(<App />);
    expect(await screen.findByText('Chưa mở được địa điểm')).toBeInTheDocument();
    expect(screen.queryByText(/0 thiết bị/)).toBeNull();
    expect(within(sidebar()).queryByRole('button', { name: /địa điểm/i })).toBeNull();
  });

  it('with an older service (no new fields): the same line, "Thử lại", and no way to switch', async () => {
    await show(null, () => ({ devices: [], location: null }));
    expect(await screen.findByRole('heading', { name: 'Chưa mở được địa điểm' })).toBeInTheDocument();
    expect(screen.queryByText('Chưa có thiết bị')).toBeNull();
    expect(screen.queryByRole('button', { name: /Địa điểm|Chọn địa điểm/ })).toBeNull();
    const reads = called('devices_list').length;
    await userEvent.click(main().getByRole('button', { name: 'Thử lại' }));
    expect(called('devices_list').length).toBeGreaterThan(reads);
  });

  it('an older service with one open location shows its name, not pressable', async () => {
    await show(null, () => ({ devices: [at20], location: 'Test' }));
    expect(await place('Test')).toBeDisabled();
  });

  it('a location that is open and really empty says "no devices"', async () => {
    await show(null, () => ({ devices: [], location: 'Tt1', locationId: 'h-tt1', locations: [locations[1]] }));
    expect(await screen.findByText('Chưa có thiết bị')).toBeInTheDocument();
    expect(screen.queryByText('Chưa mở được địa điểm')).toBeNull();
  });
});

describe('an account with no location at all (T-458)', () => {
  const nothing = () => ({ devices: [], location: null, locationId: null, locations: [], noLocations: true });
  const line = 'Tạo một địa điểm (ví dụ: Lớp học, Nhà) trong app ThingEdu trên điện thoại để thêm thiết bị thông minh.';

  it('says so, says where to create one, and can look again', async () => {
    await show(null, nothing);
    expect(await screen.findByRole('heading', { name: 'Chưa có địa điểm' })).toBeInTheDocument();
    expect(main().getByText(line)).toBeInTheDocument();
    expect(main().getByRole('button', { name: 'Thử lại' })).toBeInTheDocument();
    expect(screen.queryByText('Chưa mở được địa điểm')).toBeNull();
    expect(screen.queryByRole('button', { name: 'Thêm thiết bị' })).toBeNull();
  });

  it('home is reached, with the three products, and its strip says so', async () => {
    shell(null, nothing);
    render(<App />);
    expect(await screen.findByText('Chưa có địa điểm')).toBeInTheDocument();
    for (const name of [/ThingBlock/, /Thing Notebook/, /Thing Remote/]) {
      expect(main().getByRole('button', { name })).toBeEnabled();
    }
  });
});

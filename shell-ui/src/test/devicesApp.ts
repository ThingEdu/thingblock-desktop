/** The Devices screen over a fake shell, for the tests of changing and adding devices. */
import { render, screen, within } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import { createElement } from 'react';

import { App } from '../App';
import { handlers } from './tauriMock';

const channel = (element: number, label: string, power: string) => ({ element, label, power });
export const lamp = {
  id: 'at20', name: 'Đèn AT20', kind: 'light', room: null as string | null, power: 'on',
  channels: [channel(1, '', 'on')], capabilities: ['power', 'brightness'], brightness: 60,
};
export const gang = {
  id: 'athena', name: 'Công tắc Athena', kind: 'switch', room: 'Bàn lắp ráp' as string | null, power: 'on',
  channels: [channel(1, 'Nút 1', 'on'), channel(2, 'Nút 2', 'off')], capabilities: ['power'],
};
export const hub = {
  id: 'gw', name: 'Neo One-2', kind: 'gateway', room: null as string | null, power: 'unknown',
  channels: [], capabilities: [] as string[],
};
export const rooms = [
  { id: 'r1', name: 'Bàn lắp ráp' },
  { id: 'r2', name: 'Góc robot' },
];
export const ready = { state: 'ready', signedIn: true, thingeduState: 'active', profile: 'test' } as const;
export const adult = { state: 'signed_in', kind: 'adult', displayName: 'Cô Lan', remembered: true };
export const places = [
  { id: 'h1', name: 'Test', deviceCount: 3 },
  { id: 'h2', name: 'Tt1', deviceCount: null },
];

/** What the fake shell lists; a test changes it between two reads. */
export interface Home {
  devices: unknown[];
  location: string;
  locationId: string;
  locations: unknown[];
}

export async function openDevices(devices: unknown[] = [gang, lamp, hub], deviceRename = true) {
  const home: Home = { devices, location: 'Test', locationId: 'h1', locations: places };
  handlers.set('shell_capabilities', () => ({ devices: true, notebook: true, pair: 'test', deviceRename }));
  handlers.set('identity_state', () => adult);
  handlers.set('devices_state', () => ready);
  handlers.set('devices_list', () => ({ ...home }));
  handlers.set('devices_rooms', () => rooms);
  const view = render(createElement(App));
  await userEvent.click(
    await within(await screen.findByRole('complementary')).findByRole('button', { name: 'Thiết bị thông minh' }),
  );
  if (devices.length) await screen.findByRole('article', { name: (devices[0] as { name: string }).name });
  return { home, view };
}

export const card = (name: string) => screen.getByRole('article', { name });
export const panel = (name: string) => screen.getByRole('dialog', { name });
export const box = () => screen.getByRole('alertdialog');
export const openPanel = async (name: string) => {
  await userEvent.click(within(card(name)).getByRole('button', { name: `Chi tiết ${name}` }));
  return panel(name);
};
export const openMenu = async (name: string, item: string) => {
  await userEvent.click(within(card(name)).getByRole('button', { name: `Tuỳ chọn ${name}` }));
  await userEvent.click(screen.getByRole('menuitem', { name: item }));
};

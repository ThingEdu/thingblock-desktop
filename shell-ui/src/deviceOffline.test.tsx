import { act, fireEvent, screen, within } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import { describe, expect, it } from 'vitest';

import { box, gang, lamp, openDevices, openMenu, openPanel } from './test/devicesApp';
import { handlers } from './test/tauriMock';

describe('an offline device', () => {
  it('mockup 08: the panel says why and locks the switches and the brightness', async () => {
    await openDevices([{ ...lamp, online: false }, gang]);
    const shown = await openPanel('Đèn AT20');
    expect(shown).toHaveTextContent('Ngoại tuyến');
    expect(shown).toHaveTextContent('Thiết bị đang ngoại tuyến');
    expect(shown).toHaveTextContent('Kiểm tra nguồn điện của thiết bị.');
    expect(within(shown).getByRole('switch')).toBeDisabled();
    expect(within(shown).getByRole('slider', { name: 'Độ sáng' })).toBeDisabled();
    expect(shown).toHaveTextContent('—');
    // It can still be renamed or deleted.
    expect(within(shown).getByRole('button', { name: 'Xoá thiết bị' })).toBeEnabled();
  });

  it('mockup 22: deleting it warns that it may not have been reset', async () => {
    await openDevices([{ ...lamp, online: false }, gang]);
    await openMenu('Đèn AT20', 'Xoá');
    expect(box()).toHaveTextContent('Thiết bị đang ngoại tuyến');
    expect(box()).toHaveTextContent('Có thể nó chưa được đặt lại để thêm lại ngay.');
  });

  it('a device whose state is not known says nothing about it', async () => {
    await openDevices([{ ...lamp, online: null }, gang]);
    const shown = await openPanel('Đèn AT20');
    expect(shown).not.toHaveTextContent(/ngoại tuyến/i);
    expect(within(shown).getByRole('switch')).toBeEnabled();
  });
});

it('a brightness that is not confirmed goes back to the value of the list, and says so quietly', async () => {
  handlers.set('devices_set_brightness', () => {
    throw 'no_answer';
  });
  await openDevices();
  const shown = await openPanel('Đèn AT20');
  const slider = within(shown).getByRole('slider', { name: 'Độ sáng' });
  fireEvent.input(slider, { target: { value: '80' } });
  await act(async () => {
    slider.dispatchEvent(new Event('change', { bubbles: true }));
  });
  expect(shown).toHaveTextContent('Chưa xác nhận');
  expect(shown).not.toHaveTextContent('Thiết bị không phản hồi');
  expect(slider).toHaveValue('60');
  expect(screen.getByRole('dialog')).toBeInTheDocument();
});

it('a value remembered for an offline device is neither shown on its switch nor counted', async () => {
  await openDevices([{ ...lamp, online: false }, gang]);
  const toggle = screen.getByRole('switch', { name: 'Đèn AT20' });
  expect(toggle).not.toBeChecked();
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

// The service asked three times and heard nothing (e.g. a lamp that is not powered).
it('a device that cannot be reached is offline, and is not counted', async () => {
  const silent = { ...lamp, online: null, reachable: false, reported: false, pending: false, power: 'unknown' };
  await openDevices([silent, gang]);
  const card = screen.getByRole('article', { name: 'Đèn AT20' });
  expect(card).toHaveTextContent('Ngoại tuyến');
  expect(card).not.toHaveTextContent(/Đang lấy|Chưa rõ/);
  expect(within(card).getByRole('switch')).toBeDisabled();
  const shown = await openPanel('Đèn AT20');
  expect(shown).toHaveTextContent('Thiết bị đang ngoại tuyến');
});

it('not yet heard from is "Chưa rõ", not offline', async () => {
  await openDevices([{ ...lamp, reachable: null, reported: false, pending: false, power: 'unknown' }, gang]);
  const card = screen.getByRole('article', { name: 'Đèn AT20' });
  expect(card).toHaveTextContent('Chưa rõ trạng thái');
  expect(card).not.toHaveTextContent('Ngoại tuyến');
});

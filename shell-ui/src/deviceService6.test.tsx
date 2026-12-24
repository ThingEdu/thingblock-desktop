import { act, fireEvent, screen, within } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import { describe, expect, it } from 'vitest';

import { box, card, openDevices, openMenu, openPanel } from './test/devicesApp';
import { called, handlers } from './test/tauriMock';

// The service answers 409 to a command that a newer one for the same channel replaced.
describe('a command replaced by a newer one', () => {
  const nothingSaid = (shown: HTMLElement) =>
    expect(shown).not.toHaveTextContent(/Không phản hồi|Chưa xác nhận|Đang gửi/);

  it('says nothing on the card', async () => {
    handlers.set('devices_control', () => {
      throw 'replaced';
    });
    await openDevices();
    await userEvent.click(within(card('Đèn AT20')).getByRole('switch'));
    nothingSaid(card('Đèn AT20'));
    expect(called('devices_control')).toHaveLength(1);
  });

  it('says nothing about the brightness either', async () => {
    handlers.set('devices_set_brightness', () => {
      throw 'replaced';
    });
    await openDevices();
    const shown = await openPanel('Đèn AT20');
    const slider = within(shown).getByRole('slider', { name: 'Độ sáng' });
    fireEvent.input(slider, { target: { value: '80' } });
    await act(async () => {
      slider.dispatchEvent(new Event('change', { bubbles: true }));
    });
    nothingSaid(shown);
  });
});

describe('what a rename can answer', () => {
  const rename = async (code: string) => {
    handlers.set('devices_rename', () => {
      throw code;
    });
    await openDevices();
    await openMenu('Đèn AT20', 'Đổi tên');
    const name = within(box()).getByRole('textbox', { name: 'Tên' });
    await userEvent.clear(name);
    await userEvent.type(name, 'Đèn bàn');
    await userEvent.click(within(box()).getByRole('button', { name: 'Lưu' }));
  };

  it('a record that could not be read: nothing was changed', async () => {
    await rename('record_unread');
    expect(box()).toHaveTextContent('Chưa lưu được');
    expect(box()).toHaveTextContent('Chưa đổi gì trên máy chủ.');
  });

  // F111: the name may or may not have been saved with it.
  it('the server changed more than the name: said without claiming a save, nothing to send again', async () => {
    await rename('server_changed');
    expect(box()).toHaveTextContent('Dữ liệu thiết bị đã đổi');
    expect(box()).toHaveTextContent('Máy chủ đổi thêm dữ liệu khác của thiết bị. Tên mới có thể chưa được lưu. Hãy báo đội kỹ thuật.');
    expect(box()).not.toHaveTextContent('Tên đã lưu');
    expect(within(box()).getAllByRole('button').map((b) => b.textContent)).toEqual(['Đóng']);
  });
});

// F113: the box took the command for an online device; the device has not said it did it.
describe('a command taken but not confirmed', () => {
  it('reads "Chưa xác nhận" and stands where the service says it stands', async () => {
    let power = 'off';
    const lampNow = () => ({
      id: 'at20', name: 'Đèn AT20', kind: 'light', room: null, power, capabilities: ['power'],
      channels: [{ element: 1, label: '', power, confirmed: power !== 'on' }],
    });
    handlers.set('devices_control', () => {
      power = 'on';
      throw 'unconfirmed';
    });
    const { home } = await openDevices();
    handlers.set('devices_list', () => ({ ...home, devices: [lampNow()] }));
    await userEvent.click(screen.getByRole('button', { name: 'Làm mới' }));
    await userEvent.click(within(card('Đèn AT20')).getByRole('switch'));
    await userEvent.click(screen.getByRole('button', { name: 'Làm mới' }));
    expect(card('Đèn AT20')).toHaveTextContent('Chưa xác nhận');
    expect(card('Đèn AT20')).not.toHaveTextContent('Không phản hồi');
    expect(within(card('Đèn AT20')).getByRole('switch')).toBeChecked();
  });
});

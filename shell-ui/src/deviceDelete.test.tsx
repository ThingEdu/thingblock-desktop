import { act, screen, within } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import { describe, expect, it } from 'vitest';

import { box, card, gang, hub, lamp, openDevices, openMenu, openPanel } from './test/devicesApp';
import { called, handlers } from './test/tauriMock';

const press = (name: string) => userEvent.click(within(box()).getByRole('button', { name }));
const buttons = () => within(box()).getAllByRole('button').map((b) => b.textContent);

describe('delete', () => {
  it('AC12: asks first, with the name and what follows; Huỷ and Esc send nothing', async () => {
    await openDevices();
    await openMenu('Đèn AT20', 'Xoá');
    expect(box()).toHaveTextContent('Xoá «Đèn AT20»?');
    expect(box()).toHaveTextContent('Thiết bị rời khỏi tài khoản, muốn dùng lại phải thêm lại.');
    expect(box()).toHaveTextContent('Bài ThingBlock đang dùng sẽ báo «thiết bị lạ».');
    expect(buttons()).toEqual(['Huỷ', 'Xoá']);
    expect(within(box()).getByRole('button', { name: 'Xoá' })).toHaveClass('te-danger');
    // The safe answer has the keyboard.
    expect(within(box()).getByRole('button', { name: 'Huỷ' })).toHaveFocus();
    await press('Huỷ');
    await openMenu('Đèn AT20', 'Xoá');
    await userEvent.keyboard('{Escape}');
    expect(screen.queryByRole('alertdialog')).toBeNull();
    expect(called('devices_delete')).toHaveLength(0);
  });

  it('AC13: deletes with the confirmation, takes card and panel away and says so', async () => {
    const { home } = await openDevices();
    handlers.set('devices_delete', () => {
      home.devices = [gang, hub];
    });
    const shown = await openPanel('Đèn AT20');
    await userEvent.click(within(shown).getByRole('button', { name: 'Xoá thiết bị' }));
    await press('Xoá');
    expect(called('devices_delete').map((c) => c.args)).toEqual([{ id: 'at20', confirm: true }]);
    expect(screen.queryByRole('article', { name: 'Đèn AT20' })).toBeNull();
    expect(screen.queryByRole('dialog')).toBeNull();
    expect(screen.queryByRole('alertdialog')).toBeNull();
    expect(screen.getByText('Đã xoá thiết bị.')).toBeInTheDocument();
  });

  it('AC20: can be closed while deleting; the command runs on and its end is told', async () => {
    let finish: () => void = () => undefined;
    const { home } = await openDevices();
    handlers.set('devices_delete', () => new Promise<void>((resolve) => (finish = resolve)));
    await openMenu('Đèn AT20', 'Xoá');
    await press('Xoá');
    expect(buttons()).toEqual(['Đóng', 'Đang xoá…']);
    expect(within(box()).getByRole('button', { name: 'Đang xoá…' })).toBeDisabled();
    await press('Đóng');
    expect(screen.queryByRole('alertdialog')).toBeNull();
    home.devices = [gang, hub];
    await act(async () => finish());
    expect(screen.getByText('Đã xoá thiết bị.')).toBeInTheDocument();
    expect(screen.queryByRole('article', { name: 'Đèn AT20' })).toBeNull();
    expect(called('devices_delete')).toHaveLength(1);
  });

  it('AC14: a device that did not answer is warned about', async () => {
    handlers.set('devices_control', () => {
      throw 'no_answer';
    });
    await openDevices();
    await openMenu('Đèn AT20', 'Xoá');
    expect(box()).not.toHaveTextContent('không phản hồi');
    await press('Huỷ');
    await userEvent.click(within(card('Đèn AT20')).getByRole('switch'));
    await openMenu('Đèn AT20', 'Xoá');
    expect(box()).toHaveTextContent('Thiết bị không phản hồi');
    expect(box()).toHaveTextContent('Có thể nó chưa được đặt lại để thêm lại ngay.');
  });

  it('AC14: a failure says the device is still there and offers "Thử lại"', async () => {
    handlers.set('devices_delete', () => {
      throw 'failed';
    });
    await openDevices();
    await openMenu('Đèn AT20', 'Xoá');
    await press('Xoá');
    expect(box()).toHaveTextContent('Chưa xoá được');
    expect(box()).toHaveTextContent('Thiết bị vẫn còn trong tài khoản.');
    expect(screen.queryByText('Đã xoá thiết bị.')).toBeNull();
    await press('Thử lại');
    expect(called('devices_delete')).toHaveLength(2);
  });

  it('AC20: no answer is not a success and not "still there"; the list is read again', async () => {
    handlers.set('devices_delete', () => {
      throw 'no_answer';
    });
    await openDevices();
    await openMenu('Đèn AT20', 'Xoá');
    const reads = called('devices_list').length;
    await press('Xoá');
    expect(box()).toHaveTextContent('Chưa rõ kết quả');
    expect(box()).not.toHaveTextContent('vẫn còn trong tài khoản');
    expect(screen.queryByText('Đã xoá thiết bị.')).toBeNull();
    expect(called('devices_list').length).toBeGreaterThan(reads);
  });

  // F98: the service may say "not found" for a device its own earlier delete has taken away.
  it('"not found" on a device that the new list no longer has is a delete that happened', async () => {
    const { home } = await openDevices();
    handlers.set('devices_delete', () => {
      home.devices = [gang, hub];
      throw 'not_found';
    });
    await openMenu('Đèn AT20', 'Xoá');
    await press('Xoá');
    expect(screen.queryByRole('alertdialog')).toBeNull();
    expect(screen.getByText('Đã xoá thiết bị.')).toBeInTheDocument();
    expect(screen.queryByRole('article', { name: 'Đèn AT20' })).toBeNull();
  });

  it('"not found" on a device that is still listed is a failure', async () => {
    handlers.set('devices_delete', () => {
      throw 'not_found';
    });
    await openDevices();
    await openMenu('Đèn AT20', 'Xoá');
    await press('Xoá');
    expect(box()).toHaveTextContent('Chưa xoá được');
    expect(screen.queryByText('Đã xoá thiết bị.')).toBeNull();
  });

  it('AC15: the controller has no way to be deleted', async () => {
    await openDevices();
    await userEvent.click(within(card('Neo One-2')).getByRole('button', { name: 'Tuỳ chọn Neo One-2' }));
    const item = screen.getByRole('menuitem', { name: 'Xoá' });
    expect(item).toBeDisabled();
    expect(screen.getByRole('menu')).toHaveTextContent('Thiết bị khác đang dùng bộ này. Chưa xoá được trên máy tính.');
    await userEvent.click(item);
    expect(screen.queryByRole('alertdialog')).toBeNull();
    await userEvent.keyboard('{Escape}');
    const shown = await openPanel('Neo One-2');
    expect(within(shown).queryByRole('button', { name: /Xoá/ })).toBeNull();
    expect(shown).toHaveTextContent('Thiết bị khác đang dùng bộ này. Chưa xoá được trên máy tính.');
  });

  it('AC15: a device others hang on is refused by the service, with the same reason', async () => {
    handlers.set('devices_delete', () => {
      throw 'not_allowed';
    });
    await openDevices([lamp, gang]);
    await openMenu('Đèn AT20', 'Xoá');
    await press('Xoá');
    expect(box()).toHaveTextContent('Thiết bị khác đang dùng bộ này. Chưa xoá được trên máy tính.');
    expect(buttons()).toEqual(['Đóng']);
  });
});

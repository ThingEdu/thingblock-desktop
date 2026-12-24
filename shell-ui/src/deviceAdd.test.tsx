import { act, screen, within } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import { describe, expect, it } from 'vitest';

import { box, card, gang, hub, lamp, openDevices } from './test/devicesApp';
import { called, emit, handlers } from './test/tauriMock';

const candidates = [
  { id: 'c1', name: 'Đèn mới', rssi: -48 },
  { id: 'c2', name: 'Ổ cắm mới', rssi: -80 },
];
const step = (name: string, more: object = {}) =>
  act(async () =>
    emit('devices://pair', {
      session: 'p1',
      step: name,
      percent: 0,
      mayHaveChanged: false,
      candidates: [],
      error: null,
      deviceId: null,
      ...more,
    }),
  );
const press = (name: string) => userEvent.click(within(box()).getByRole('button', { name }));
const wizard = () => screen.getByRole('alertdialog', { name: 'Thêm thiết bị' });
const sent = () => ['devices_pair_start', 'devices_pair_select', 'devices_pair_finish'].flatMap((c) => called(c));

async function open(devices: unknown[] = [gang, lamp, hub]) {
  handlers.set('devices_pair_hubs', () => [{ id: 'gw', name: 'Neo One-2' }]);
  handlers.set('devices_pair_start', () => 'p1');
  const shell = await openDevices(devices);
  await userEvent.click(screen.getAllByRole('button', { name: 'Thêm thiết bị' })[0]);
  return shell;
}
const mesh = () => userEvent.click(within(box()).getByRole('button', { name: /Đèn, ổ cắm, công tắc/ }));
const toChoose = async () => {
  await mesh();
  await press('Tìm thiết bị');
  await step('choose', { candidates });
};
const toPairing = async () => {
  await toChoose();
  await press('Thêm');
  await press('Ghép thiết bị');
};

describe('add a device', () => {
  it('AC17: says the location and offers the two kinds; the controller is only explained', async () => {
    await open();
    expect(wizard()).toHaveTextContent('Địa điểm: Test');
    await userEvent.click(within(box()).getByRole('button', { name: /Bộ điều khiển trung tâm/ }));
    expect(box()).toHaveTextContent('Thêm trên màn hình của hộp');
    expect(box()).toHaveTextContent('Bấm «Thêm thiết bị này»');
    await press('Quay lại');
    await press('Huỷ');
    expect(screen.queryByRole('alertdialog')).toBeNull();
    expect(sent()).toHaveLength(0);
    expect(called('devices_pair_hubs')).toHaveLength(0);
  });

  it('goes controller, search, choose, confirm, pair, name, done, in that order', async () => {
    const { home } = await open();
    await mesh();
    expect(box()).toHaveTextContent('Chọn bộ điều khiển trung tâm');
    expect(within(box()).getByRole('radio', { name: /Neo One-2/ })).toBeChecked();
    await press('Tìm thiết bị');
    expect(called('devices_pair_start').map((c) => c.args)).toEqual([{ hub: 'gw' }]);
    await step('loading');
    expect(box()).toHaveTextContent('Đang chuẩn bị tìm thiết bị…');
    await step('scanning', { candidates: [candidates[0]] });
    expect(box()).toHaveTextContent('Đang tìm thiết bị qua Bluetooth…');
    expect(box()).toHaveTextContent('Đã thấy 1 thiết bị.');
    await step('choose', { candidates });
    expect(within(box()).getAllByRole('radio')).toHaveLength(2);
    expect(box()).toHaveTextContent('Sóng gần');
    expect(box()).toHaveTextContent('Sóng xa');
    await userEvent.click(within(box()).getByRole('radio', { name: /Đèn mới/ }));
    await press('Thêm');
    // Asked before anything is written.
    expect(box()).toHaveTextContent('Ghép «Đèn mới» vào Neo One-2?');
    expect(called('devices_pair_select')).toHaveLength(0);
    await press('Ghép thiết bị');
    expect(called('devices_pair_select').map((c) => c.args)).toEqual([{ session: 'p1', candidate: 'c1', confirm: true }]);
    await step('identifying');
    expect(box()).toHaveTextContent('Đang kết nối và nhận diện thiết bị…');
    await step('commissioning', { percent: 60, mayHaveChanged: true });
    expect(box()).toHaveTextContent('Đang ghép thiết bị…');
    expect(box()).toHaveTextContent('60%');
    await step('naming', { mayHaveChanged: true });
    expect(within(box()).getByRole('textbox', { name: 'Tên' })).toHaveValue('Đèn mới');
    await userEvent.click(within(box()).getByRole('radio', { name: 'Góc robot' }));
    await press('Xong');
    expect(called('devices_pair_finish').map((c) => c.args)).toEqual([{ session: 'p1', name: 'Đèn mới', room: 'r2' }]);
    await step('syncing', { mayHaveChanged: true });
    expect(box()).toHaveTextContent('Đang lưu thiết bị…');
    home.devices = [gang, lamp, hub, { ...lamp, id: 'new1', name: 'Đèn mới' }];
    await step('done', { deviceId: 'new1', mayHaveChanged: true });
    expect(box()).toHaveTextContent('Đã thêm thiết bị');
    await press('Xong');
    expect(screen.queryByRole('alertdialog')).toBeNull();
    expect(card('Đèn mới')).toHaveClass('te-dev-new');
    expect(called('devices_pair_cancel')).toHaveLength(0);
  });

  it('AC9: an empty or taken name is not sent', async () => {
    await open();
    await toPairing();
    await step('naming', { mayHaveChanged: true });
    const name = within(box()).getByRole('textbox', { name: 'Tên' });
    await userEvent.clear(name);
    await press('Xong');
    expect(box()).toHaveTextContent('Nhập tên.');
    await userEvent.type(name, 'neo one-2');
    await press('Xong');
    expect(box()).toHaveTextContent('Tên này đã có.');
    expect(called('devices_pair_finish')).toHaveLength(0);
  });

  it.each(['no_answer', 'failed'])(
    'a name that could not be saved ("%s") stays on the naming step: the device is on the controller',
    async (code) => {
      handlers.set('devices_pair_finish', () => {
        throw code;
      });
      await open();
      await toPairing();
      await step('naming', { mayHaveChanged: true });
      await press('Xong');
      expect(box()).toHaveTextContent(code === 'failed' ? 'Chưa lưu được' : 'Chưa rõ kết quả');
      expect(within(box()).getByRole('textbox', { name: 'Tên' })).toHaveValue('Đèn mới');
      await press('Huỷ');
      expect(screen.getByRole('alertdialog', { name: 'Dừng thêm thiết bị?' })).toBeInTheDocument();
      expect(called('devices_pair_cancel')).toHaveLength(0);
    },
  );

  it('AC18: no controller says how to get one and can look again', async () => {
    await open([]);
    handlers.set('devices_pair_hubs', () => []);
    await mesh();
    expect(box()).toHaveTextContent('Chưa có bộ điều khiển trung tâm');
    expect(box()).toHaveTextContent('Thêm trên màn hình của hộp, rồi thử lại.');
    await press('Cách thêm');
    expect(box()).toHaveTextContent('Mở màn hình của bộ điều khiển');
    await press('Quay lại');
    await press('Thử lại');
    expect(called('devices_pair_hubs').length).toBeGreaterThan(1);
    await press('Huỷ');
    expect(screen.queryByRole('alertdialog')).toBeNull();
  });

  it('nothing found: says what to check and searches again', async () => {
    await open();
    await mesh();
    await press('Tìm thiết bị');
    await step('choose');
    expect(box()).toHaveTextContent('Không tìm thấy thiết bị');
    expect(box()).toHaveTextContent('Bluetooth');
    await press('Tìm lại');
    expect(called('devices_pair_scan').map((c) => c.args)).toEqual([{ session: 'p1' }]);
  });

  it.each([
    [false, 'Chưa thêm được thiết bị'],
    [true, 'Thiết bị có thể đã ghép một phần.'],
  ])('a failure (something written: %s) can be tried again', async (changed, message) => {
    await open();
    await toPairing();
    await step('failed', { error: 'commission_failed', mayHaveChanged: changed });
    expect(box()).toHaveTextContent(message);
    await press('Thử lại');
    expect(box()).toHaveTextContent('Chọn bộ điều khiển trung tâm');
  });

  it('a start that is refused is a failure with a way on', async () => {
    await open();
    handlers.set('devices_pair_start', () => {
      throw 'hub_unavailable';
    });
    await mesh();
    await press('Tìm thiết bị');
    expect(box()).toHaveTextContent('Chưa thêm được thiết bị');
  });

  it.each(['choose', 'scanning'])('AC19: closing at "%s" cancels at once', async (at) => {
    await open();
    await mesh();
    await press('Tìm thiết bị');
    await step(at, { candidates });
    await userEvent.keyboard('{Escape}');
    expect(screen.queryByRole('alertdialog')).toBeNull();
    expect(called('devices_pair_cancel')).toHaveLength(1);
  });

  it('AC19: once it may be written, closing asks first', async () => {
    await open();
    await toPairing();
    await step('commissioning', { percent: 40, mayHaveChanged: true });
    await press('Huỷ');
    const ask = screen.getByRole('alertdialog', { name: 'Dừng thêm thiết bị?' });
    expect(ask).toHaveTextContent('Dừng lúc này không hoàn tác được.');
    await userEvent.click(within(ask).getByRole('button', { name: 'Tiếp tục' }));
    expect(called('devices_pair_cancel')).toHaveLength(0);
    await userEvent.keyboard('{Escape}');
    await userEvent.click(screen.getByRole('button', { name: 'Dừng và đóng' }));
    expect(screen.queryByRole('alertdialog')).toBeNull();
    expect(called('devices_pair_cancel')).toHaveLength(1);
  });

  it('"Quay lại" from the devices ends the search and returns to the controller', async () => {
    await open();
    await toChoose();
    await press('Quay lại');
    expect(called('devices_pair_cancel')).toHaveLength(1);
    expect(box()).toHaveTextContent('Chọn bộ điều khiển trung tâm');
  });

  it('leaving the screen or losing the account cancels', async () => {
    await open();
    await toChoose();
    await act(async () => emit('identity://changed', { state: 'guest', remembered: false }));
    expect(screen.queryByRole('alertdialog')).toBeNull();
    expect(called('devices_pair_cancel')).toHaveLength(1);
  });
});

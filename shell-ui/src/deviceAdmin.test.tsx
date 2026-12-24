import { act, fireEvent, screen, within } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import { describe, expect, it, vi } from 'vitest';

import { box, card, gang, hub, lamp, openDevices, openMenu, openPanel, panel } from './test/devicesApp';
import { called, handlers } from './test/tauriMock';
import { POLL_MS } from './useClassDevices';

const never = () => new Promise<never>(() => undefined);
const nameBox = () => within(box()).getByRole('textbox', { name: 'Tên' });
const save = () => userEvent.click(within(box()).getByRole('button', { name: 'Lưu' }));
const retype = async (name: string) => {
  await userEvent.clear(nameBox());
  if (name) await userEvent.type(nameBox(), name);
};

describe('the detail panel', () => {
  it('opens from the name, keeps the list, and closes by ×, outside and Esc', async () => {
    await openDevices();
    const shown = await openPanel('Công tắc Athena');
    expect(within(shown).getAllByRole('switch').map((s) => s.getAttribute('aria-label'))).toEqual([
      'Công tắc Athena · Nút 1',
      'Công tắc Athena · Nút 2',
    ]);
    expect(shown).toHaveTextContent('Bàn lắp ráp');
    expect(shown).toHaveTextContent('Công tắc · 2 kênh');
    expect(card('Đèn AT20')).toBeInTheDocument();
    await userEvent.click(within(shown).getByRole('button', { name: 'Đóng' }));
    expect(screen.queryByRole('dialog')).toBeNull();
    await openPanel('Đèn AT20');
    await userEvent.click(screen.getByTestId('te-panel-outside'));
    expect(screen.queryByRole('dialog')).toBeNull();
    await openPanel('Đèn AT20');
    await userEvent.keyboard('{Escape}');
    expect(screen.queryByRole('dialog')).toBeNull();
    // Esc closed the panel only: still on the Devices screen.
    expect(card('Đèn AT20')).toBeInTheDocument();
  });

  it('switches from the panel', async () => {
    await openDevices();
    const shown = await openPanel('Công tắc Athena');
    await userEvent.click(within(shown).getByRole('switch', { name: 'Công tắc Athena · Nút 2' }));
    expect(called('devices_control')[0].args).toEqual({ id: 'athena', element: 2, on: true });
  });

  it('AC5: brightness is one command when the slider is let go', async () => {
    await openDevices();
    const shown = await openPanel('Đèn AT20');
    const slider = within(shown).getByRole('slider', { name: 'Độ sáng' });
    expect(slider).toHaveValue('60');
    fireEvent.input(slider, { target: { value: '70' } });
    fireEvent.input(slider, { target: { value: '80' } });
    expect(called('devices_set_brightness')).toHaveLength(0);
    expect(shown).toHaveTextContent('80%');
    await act(async () => {
      slider.dispatchEvent(new Event('change', { bubbles: true }));
    });
    expect(called('devices_set_brightness').map((c) => c.args)).toEqual([{ id: 'at20', value: 80 }]);
  });

  it('AC7: a command the service cannot give says so in the panel and can be tried again', async () => {
    handlers.set('devices_control', () => {
      throw 'unavailable';
    });
    await openDevices();
    const shown = await openPanel('Đèn AT20');
    await userEvent.click(within(shown).getByRole('switch', { name: 'Đèn AT20' }));
    expect(shown).toHaveTextContent('Thiết bị không phản hồi');
    expect(within(shown).getAllByRole('button', { name: 'Thử lại' })).toHaveLength(1);
    expect(within(shown).getByRole('switch', { name: 'Đèn AT20' })).toBeChecked();
    await userEvent.click(within(shown).getByRole('button', { name: 'Thử lại' }));
    expect(called('devices_control')).toHaveLength(2);
  });

  it('a press in the panel locks nothing: the switch moves at once and takes the next press', async () => {
    handlers.set('devices_control', never);
    await openDevices();
    const shown = await openPanel('Đèn AT20');
    const toggle = within(shown).getByRole('switch', { name: 'Đèn AT20' });
    await userEvent.click(toggle);
    expect(toggle).not.toBeChecked();
    expect(toggle).toBeEnabled();
    await userEvent.click(toggle);
    expect(toggle).toBeChecked();
    expect(called('devices_control').map((c) => c.args.on)).toEqual([false, true]);
  });

  it('a brightness on its way locks nothing and the latest one wins', async () => {
    let fail: (code: string) => void = () => undefined;
    handlers.set('devices_set_brightness', () =>
      called('devices_set_brightness').length === 1 ? new Promise<void>((_, reject) => (fail = reject)) : never(),
    );
    await openDevices();
    const shown = await openPanel('Đèn AT20');
    const slider = within(shown).getByRole('slider', { name: 'Độ sáng' });
    const release = async (value: string) => {
      fireEvent.input(slider, { target: { value } });
      await act(async () => {
        slider.dispatchEvent(new Event('change', { bubbles: true }));
      });
    };
    await release('80');
    expect(slider).toBeEnabled();
    await release('30');
    expect(called('devices_set_brightness').map((c) => c.args.value)).toEqual([80, 30]);
    await act(async () => fail('unavailable'));
    expect(slider).toHaveValue('30');
    expect(shown).not.toHaveTextContent('không phản hồi');
  });

  it('the controller shows information only, with no way to delete it', async () => {
    await openDevices();
    const shown = await openPanel('Neo One-2');
    expect(within(shown).queryByRole('switch')).toBeNull();
    expect(within(shown).queryByRole('button', { name: /Xoá|Lập trình/ })).toBeNull();
    expect(shown).toHaveTextContent('Bộ điều khiển');
  });

  it('a lamp without brightness has no slider', async () => {
    await openDevices([{ ...lamp, capabilities: ['power'], brightness: undefined }]);
    expect(within(await openPanel('Đèn AT20')).queryByRole('slider')).toBeNull();
  });
});

describe('the ⋯ menu', () => {
  it('has rename, group and program, and leaves with Esc', async () => {
    await openDevices();
    await userEvent.click(within(card('Đèn AT20')).getByRole('button', { name: 'Tuỳ chọn Đèn AT20' }));
    expect(screen.getAllByRole('menuitem').map((i) => i.textContent)).toEqual(['Đổi tên', 'Đổi nhóm', 'Lập trình', 'Xoá']);
    await userEvent.keyboard('{Escape}');
    expect(screen.queryByRole('menu')).toBeNull();
    expect(card('Đèn AT20')).toBeInTheDocument();
  });
});

describe('rename', () => {
  it('AC8: sends the trimmed name and reads the list again', async () => {
    const { home } = await openDevices();
    handlers.set('devices_rename', (args) => {
      home.devices = [gang, { ...lamp, name: String(args.name) }, hub];
    });
    await openMenu('Đèn AT20', 'Đổi tên');
    expect(nameBox()).toHaveValue('Đèn AT20');
    await retype('  Đèn bàn  ');
    await save();
    expect(called('devices_rename').map((c) => c.args)).toEqual([{ id: 'at20', name: 'Đèn bàn' }]);
    expect(await screen.findByRole('article', { name: 'Đèn bàn' })).toBeInTheDocument();
    expect(screen.queryByRole('alertdialog')).toBeNull();
  });

  it.each([
    ['', 'Nhập tên.'],
    ['   ', 'Nhập tên.'],
    ['neo ONE-2', 'Tên này đã có.'],
    ['CÔNG TẮC ATHENA', 'Tên này đã có.'],
  ])('AC9: "%s" is refused and nothing is sent', async (typed, message) => {
    await openDevices();
    await openMenu('Đèn AT20', 'Đổi tên');
    await retype(typed);
    await save();
    expect(box()).toHaveTextContent(message);
    expect(called('devices_rename')).toHaveLength(0);
  });

  it('AC9: a channel name taken on the same device', async () => {
    await openDevices();
    const shown = await openPanel('Công tắc Athena');
    await userEvent.click(within(shown).getByRole('button', { name: 'Đổi tên Nút 2' }));
    expect(box()).toHaveTextContent('Đổi tên kênh');
    await retype('nút 1');
    await save();
    expect(box()).toHaveTextContent('Tên này đã có.');
    await retype('Quạt');
    await save();
    expect(called('devices_rename_channel').map((c) => c.args)).toEqual([{ id: 'athena', element: 2, name: 'Quạt' }]);
  });

  it('AC10, AC20: locked while saving, can be closed, and the command runs on', async () => {
    handlers.set('devices_rename', never);
    await openDevices();
    await openMenu('Đèn AT20', 'Đổi tên');
    await retype('Đèn bàn');
    await save();
    expect(within(box()).getByRole('button', { name: 'Đang lưu…' })).toBeDisabled();
    await userEvent.click(within(box()).getByRole('button', { name: 'Đóng' }));
    expect(screen.queryByRole('alertdialog')).toBeNull();
    expect(called('devices_rename')).toHaveLength(1);
  });

  it.each([
    ['failed', 'Chưa lưu được'],
    ['no_answer', 'Chưa rõ kết quả'],
  ])('AC10: "%s" keeps the typed name', async (code, message) => {
    handlers.set('devices_rename', () => {
      throw code;
    });
    await openDevices();
    await openMenu('Đèn AT20', 'Đổi tên');
    await retype('Đèn bàn');
    const reads = called('devices_list').length;
    await save();
    expect(box()).toHaveTextContent(message);
    expect(nameBox()).toHaveValue('Đèn bàn');
    expect(called('devices_list').length).toBeGreaterThan(reads);
  });

  it('a name the shell finds taken says so', async () => {
    handlers.set('devices_rename', () => {
      throw 'name_taken';
    });
    await openDevices();
    await openMenu('Đèn AT20', 'Đổi tên');
    await retype('Đèn mới');
    await save();
    expect(box()).toHaveTextContent('Tên này đã có.');
  });
});

describe('group', () => {
  it('AC11: chooses one of the groups of the location', async () => {
    await openDevices();
    await openMenu('Công tắc Athena', 'Đổi nhóm');
    const radios = await within(box()).findAllByRole('radio');
    // A device cannot be taken out of every group, so "Chưa xếp nhóm" is not offered to one that has a group.
    expect(radios.map((r) => r.closest('label')?.textContent)).toEqual(['Bàn lắp ráp', 'Góc robot']);
    expect(radios[0]).toBeChecked();
    expect(within(box()).getByRole('button', { name: 'Lưu' })).toBeDisabled();
    await userEvent.click(radios[1]);
    await save();
    expect(called('devices_set_room').map((c) => c.args)).toEqual([{ id: 'athena', room: 'r2' }]);
    expect(screen.queryByRole('alertdialog')).toBeNull();
  });

  it('an ungrouped device starts on "Chưa xếp nhóm"; a failure says so', async () => {
    handlers.set('devices_set_room', () => {
      throw 'failed';
    });
    await openDevices();
    await openMenu('Đèn AT20', 'Đổi nhóm');
    const radios = await within(box()).findAllByRole('radio');
    expect(radios[0].closest('label')).toHaveTextContent('Chưa xếp nhóm');
    expect(radios[0]).toBeChecked();
    await userEvent.click(radios[2]);
    await save();
    expect(box()).toHaveTextContent('Chưa đổi được nhóm');
  });

  it('AC11: a location with no group points at the phone app', async () => {
    await openDevices();
    handlers.set('devices_rooms', () => []);
    await openMenu('Đèn AT20', 'Đổi nhóm');
    expect(await within(box()).findByText(/Tạo nhóm bằng app ThingEdu trên điện thoại/)).toBeInTheDocument();
    await userEvent.click(within(box()).getByRole('button', { name: 'Đóng' }));
    expect(screen.queryByRole('alertdialog')).toBeNull();
  });
});

describe('the location moves by itself', () => {
  it('says so, and does not pull the open panel away', async () => {
    vi.useFakeTimers({ shouldAdvanceTime: true });
    try {
      const { home } = await openDevices();
      await openPanel('Đèn AT20');
      Object.assign(home, { devices: [], location: 'Tt1', locationId: 'h2' });
      await act(() => vi.advanceTimersByTimeAsync(POLL_MS));
      expect(screen.getByText('Đã chuyển sang Tt1.')).toBeInTheDocument();
      expect(panel('Đèn AT20')).toHaveTextContent('Thiết bị không còn ở địa điểm này.');
      expect(within(panel('Đèn AT20')).queryByRole('switch')).toBeNull();
    } finally {
      vi.useRealTimers();
    }
  });

  it('a location the person chose is not announced', async () => {
    const { home } = await openDevices();
    handlers.set('devices_set_location', () => {
      Object.assign(home, { devices: [], location: 'Tt1', locationId: 'h2' });
    });
    await userEvent.click(screen.getByRole('button', { name: /^Địa điểm/ }));
    await userEvent.click(screen.getByRole('menuitemradio', { name: /Tt1/ }));
    expect(screen.queryByText('Đã chuyển sang Tt1.')).toBeNull();
    // An unknown number of devices is never "0".
    expect(screen.queryByText(/0 thiết bị/)).toBeNull();
  });
});

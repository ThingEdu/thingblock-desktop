import { screen, within } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import { describe, expect, it } from 'vitest';

import { card, gang, hub, lamp, openDevices, openPanel } from './test/devicesApp';

// F107: renaming overwrites other fields of the device on Rogo's server, so the app does not offer it.
describe('while renaming is off', () => {
  const open = () => openDevices([gang, lamp, hub], false);

  it('the card menu has no "Đổi tên"', async () => {
    await open();
    await userEvent.click(within(card('Đèn AT20')).getByRole('button', { name: 'Tuỳ chọn Đèn AT20' }));
    expect(screen.getAllByRole('menuitem').map((i) => i.textContent)).toEqual(['Đổi nhóm', 'Lập trình', 'Xoá']);
  });

  it.each(['Công tắc Athena', 'Đèn AT20', 'Neo One-2'])('the panel of %s has no pencil', async (name) => {
    await open();
    const shown = await openPanel(name);
    expect(within(shown).queryByRole('button', { name: /Đổi tên/ })).toBeNull();
    expect(within(shown).getByRole('button', { name: 'Đổi nhóm' })).toBeInTheDocument();
  });
});

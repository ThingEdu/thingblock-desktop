import { act, render, screen } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import { useState } from 'react';
import { describe, expect, it, vi } from 'vitest';

import { BackButton, Button } from './button';
import { Avatar, initial, Menu, SegmentedControl, Switch } from './controls';
import { useEscape } from './layout';

const LANGS = [
  { value: 'vi', label: 'Tiếng Việt' },
  { value: 'en', label: 'English' },
] as const;

describe('buttons', () => {
  it('a disabled button does nothing', async () => {
    const press = vi.fn();
    render(
      <Button disabled onPress={press}>
        Gửi lại mã
      </Button>,
    );
    await userEvent.click(screen.getByRole('button'));
    expect(press).not.toHaveBeenCalled();
  });

  it('two clicks in the same tick send once', () => {
    const press = vi.fn(() => new Promise<void>(() => undefined));
    render(<Button onPress={press}>Đăng nhập</Button>);
    const button = screen.getByRole('button');
    act(() => {
      button.click();
      button.click();
    });
    expect(press).toHaveBeenCalledTimes(1);
    expect(button).toBeDisabled();
  });

  it('the back button is named for screen readers', () => {
    render(<BackButton label="Quay lại" onPress={() => undefined} />);
    expect(screen.getByRole('button', { name: 'Quay lại' })).toBeInTheDocument();
  });
});

describe('segmented control', () => {
  function Seg() {
    const [lang, setLang] = useState<'vi' | 'en'>('vi');
    return <SegmentedControl label="Ngôn ngữ" options={LANGS} value={lang} onChange={setLang} />;
  }

  it('is one Tab stop and arrows move the choice', async () => {
    render(<Seg />);
    await userEvent.tab();
    expect(screen.getByRole('radio', { name: 'Tiếng Việt' })).toHaveFocus();
    await userEvent.keyboard('{ArrowRight}');
    expect(screen.getByRole('radio', { name: 'English' })).toHaveFocus();
    expect(screen.getByRole('radio', { name: 'English' })).toBeChecked();
  });
});

describe('menu', () => {
  function setup() {
    const select = vi.fn();
    const back = vi.fn();
    function Screen() {
      useEscape(back);
      return <Menu trigger="Tiếng Việt" options={LANGS} value="vi" onSelect={select} />;
    }
    render(<Screen />);
    return { select, back, trigger: screen.getByRole('button', { name: 'Tiếng Việt' }) };
  }

  it('opens on the chosen item, arrows move, choosing closes', async () => {
    const { select, trigger } = setup();
    await userEvent.click(trigger);
    expect(screen.getByRole('menuitemradio', { name: 'Tiếng Việt' })).toHaveFocus();
    await userEvent.keyboard('{ArrowDown}{Enter}');
    expect(select).toHaveBeenCalledWith('en');
    expect(screen.queryByRole('menu')).toBeNull();
    expect(trigger).toHaveFocus();
  });

  it('Esc closes the menu only, not the screen behind it', async () => {
    const { back, trigger } = setup();
    await userEvent.click(trigger);
    await userEvent.keyboard('{Escape}');
    expect(screen.queryByRole('menu')).toBeNull();
    expect(back).not.toHaveBeenCalled();
    await userEvent.keyboard('{Escape}');
    expect(back).toHaveBeenCalledTimes(1);
  });

  it('a click outside closes it', async () => {
    const { select, trigger } = setup();
    await userEvent.click(trigger);
    await userEvent.click(screen.getByTestId('te-menu-outside'));
    expect(screen.queryByRole('menu')).toBeNull();
    expect(select).not.toHaveBeenCalled();
  });
});

describe('menu of commands', () => {
  it('holds three plain items', async () => {
    const select = vi.fn();
    const items = [
      { value: 'look', label: 'Giao diện' },
      { value: 'debug', label: 'Gỡ lỗi' },
      { value: 'about', label: 'Giới thiệu' },
    ];
    render(<Menu trigger="Cài đặt" options={items} onSelect={select} />);
    await userEvent.click(screen.getByRole('button', { name: 'Cài đặt' }));
    expect(screen.getAllByRole('menuitem')).toHaveLength(3);
    await userEvent.keyboard('{ArrowUp}{Enter}');
    expect(select).toHaveBeenCalledWith('about');
  });
});

describe('avatar and switch', () => {
  it('takes the first letter of the name, accent kept', () => {
    expect(initial('  đỗ An')).toBe('Đ');
    expect(initial('')).toBe('');
    render(<Avatar name="ân" label="Tài khoản" onPress={() => undefined} />);
    expect(screen.getByRole('button', { name: 'Tài khoản' })).toHaveTextContent('Â');
  });

  it('a switch says its state and toggles', async () => {
    const toggle = vi.fn();
    render(<Switch checked label="Đèn bàn" onToggle={toggle} />);
    expect(screen.getByRole('switch', { name: 'Đèn bàn' })).toBeChecked();
    await userEvent.click(screen.getByRole('switch'));
    expect(toggle).toHaveBeenCalledTimes(1);
  });
});

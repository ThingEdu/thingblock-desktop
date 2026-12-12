import { render, screen } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import { afterEach, describe, expect, it } from 'vitest';

import { App } from '../App';
import { TABLES, setLang, t } from './index';

afterEach(() => setLang('vi'));

describe('i18n', () => {
  it('has every key in both languages, none empty', () => {
    expect(Object.keys(TABLES.en).sort()).toEqual(Object.keys(TABLES.vi).sort());
    for (const lang of ['vi', 'en'] as const) {
      for (const [key, text] of Object.entries(TABLES[lang])) {
        expect(text.trim(), `${lang}:${key}`).not.toBe('');
      }
    }
  });

  it('keeps the same {variables} in both languages', () => {
    const vars = (s: string) => (s.match(/\{\w+\}/g) ?? []).sort().join();
    for (const key of Object.keys(TABLES.vi) as Array<keyof typeof TABLES.vi>) {
      expect(vars(TABLES.en[key]), key).toBe(vars(TABLES.vi[key]));
    }
  });

  it('is Vietnamese by default, even when the computer is set to English', () => {
    Object.defineProperty(window.navigator, 'language', { value: 'en-US', configurable: true });
    expect(t('login.submit')).toBe('Đăng nhập');
  });

  it('switches the home screen to English at once and back, and the programming tile keeps its name', async () => {
    render(<App />);
    expect(screen.getByLabelText('Email hoặc mã học sinh')).toBeInTheDocument();
    await userEvent.selectOptions(screen.getByLabelText('Ngôn ngữ'), 'en');
    expect(screen.getByLabelText('Email or student ID')).toBeInTheDocument();
    expect(screen.getByRole('button', { name: 'Sign in' })).toBeInTheDocument();
    expect(screen.getByRole('button', { name: 'ThingBlock' })).toBeInTheDocument();
    expect(screen.getByRole('button', { name: /Notebook/ })).toBeInTheDocument();
    expect(screen.queryByText('Mật khẩu')).toBeNull();
    await userEvent.selectOptions(screen.getByLabelText('Language'), 'vi');
    expect(screen.getByLabelText('Email hoặc mã học sinh')).toBeInTheDocument();
  });

  it('tells the shell the language so the window title follows', async () => {
    const { called } = await import('../test/tauriMock');
    render(<App />);
    await userEvent.selectOptions(screen.getByLabelText('Ngôn ngữ'), 'en');
    const langs = called('home_language').map((c) => c.args.lang);
    expect(langs[0]).toBe('vi');
    expect(langs.at(-1)).toBe('en');
  });

  it('the empty-box error says "mã học sinh", not "tên đăng nhập", in both languages', () => {
    expect(TABLES.vi['login.missingEmail']).toBe('Nhập email hoặc mã học sinh.');
    expect(TABLES.en['login.missingEmail']).toContain('student ID');
    expect(JSON.stringify(TABLES.vi)).not.toContain('tên đăng nhập');
  });

  it('the English sign-in box has at most 22 visible words', async () => {
    setLang('en');
    render(<App />);
    const box = document.querySelector('.signin-box') as HTMLElement;
    const words = (box.textContent ?? '').split(/\s+/).filter((w) => /\p{L}/u.test(w));
    expect(words.length).toBeLessThanOrEqual(22);
  });
});

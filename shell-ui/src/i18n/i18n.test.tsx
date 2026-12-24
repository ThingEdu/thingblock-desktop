import { render, screen } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import { afterEach, describe, expect, it, vi } from 'vitest';

import { App } from '../App';
import { shellAnswered } from '../test/tauriMock';
import { EDITOR_LOCALE_KEY, TABLES, getLang, setLang, t } from './index';

afterEach(() => {
  setLang('vi');
  window.localStorage.clear();
});

/** The signed-out language menu, top right. */
async function choose(now: string, next: string) {
  await userEvent.click(screen.getByRole('button', { name: now }));
  await userEvent.click(screen.getByRole('menuitemradio', { name: next }));
}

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

  it('switches the front page to English at once and back, and the product keeps its name', async () => {
    render(<App />);
    await shellAnswered();
    expect(screen.getByLabelText('Email hoặc mã học sinh')).toBeInTheDocument();
    await choose('Tiếng Việt', 'English');
    expect(screen.getByLabelText('Email or student ID')).toBeInTheDocument();
    expect(screen.getByRole('button', { name: 'Sign in' })).toBeInTheDocument();
    expect(screen.getByText('ThingBlock')).toBeInTheDocument();
    expect(screen.getByText('Thing Notebook')).toBeInTheDocument();
    expect(screen.queryByText('Mật khẩu')).toBeNull();
    await choose('English', 'Tiếng Việt');
    expect(screen.getByLabelText('Email hoặc mã học sinh')).toBeInTheDocument();
  });

  it('tells the shell the language so the window title follows', async () => {
    const { called } = await import('../test/tauriMock');
    render(<App />);
    await shellAnswered();
    await choose('Tiếng Việt', 'English');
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
    await shellAnswered();
    const box = document.querySelector('.te-signin') as HTMLElement;
    const words = (box.textContent ?? '').split(/\s+/).filter((w) => /\p{L}/u.test(w));
    expect(words.length).toBeLessThanOrEqual(22);
  });

  it('writes the home screen language to the editor at every start, whatever the editor had', async () => {
    // What the PO's computer holds: the home screen opens in Vietnamese, the editor had English.
    window.localStorage.clear();
    window.localStorage.setItem('thingedu.lang', 'vi');
    window.localStorage.setItem(EDITOR_LOCALE_KEY, 'en');
    vi.resetModules();
    const fresh = await import('./index');
    expect(fresh.getLang()).toBe('vi');
    expect(window.localStorage.getItem(EDITOR_LOCALE_KEY)).toBe('vi');
    // Nothing stored at all: the default is written too.
    window.localStorage.clear();
    vi.resetModules();
    await import('./index');
    expect(window.localStorage.getItem(EDITOR_LOCALE_KEY)).toBe('vi');
  });

  it('writes the editor language again when the language in use is chosen again', async () => {
    render(<App />);
    await shellAnswered();
    window.localStorage.setItem(EDITOR_LOCALE_KEY, 'en');
    await choose('Tiếng Việt', 'Tiếng Việt');
    expect(getLang()).toBe('vi');
    expect(window.localStorage.getItem(EDITOR_LOCALE_KEY)).toBe('vi');
  });

  it('writes the editor language on a change', () => {
    setLang('en');
    expect(window.localStorage.getItem(EDITOR_LOCALE_KEY)).toBe('en');
    setLang('vi');
    expect(window.localStorage.getItem(EDITOR_LOCALE_KEY)).toBe('vi');
  });

  it('drops an English left by an earlier build once, in the editor too', async () => {
    window.localStorage.clear();
    window.localStorage.setItem('thingedu.lang', 'en');
    window.localStorage.setItem(EDITOR_LOCALE_KEY, 'en');
    vi.resetModules();
    const fresh = await import('./index');
    expect(fresh.getLang()).toBe('vi');
    expect(window.localStorage.getItem(EDITOR_LOCALE_KEY)).toBe('vi');
    expect(window.localStorage.getItem('thingedu.lang')).toBeNull();
    // From now on the choice is kept across restarts.
    fresh.setLang('en');
    vi.resetModules();
    expect((await import('./index')).getLang()).toBe('en');
    expect(window.localStorage.getItem(EDITOR_LOCALE_KEY)).toBe('en');
  });

  it('works when storage is not available', () => {
    const spy = vi.spyOn(window.localStorage, 'setItem').mockImplementation(() => {
      throw new Error('blocked');
    });
    expect(() => setLang('en')).not.toThrow();
    spy.mockRestore();
  });
});

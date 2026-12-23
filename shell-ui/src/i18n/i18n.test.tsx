import { render, screen } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import { afterEach, describe, expect, it, vi } from 'vitest';

import { App } from '../App';
import { EDITOR_LOCALE_KEY, TABLES, getLang, setLang, t } from './index';

afterEach(() => {
  setLang('vi');
  window.localStorage.clear();
});

/** The guest's language menu, top right. */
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

  it('switches the home screen to English at once and back, and the programming tile keeps its name', async () => {
    render(<App />);
    expect(screen.getByLabelText('Email hoặc mã học sinh')).toBeInTheDocument();
    await choose('Tiếng Việt', 'English');
    expect(screen.getByLabelText('Email or student ID')).toBeInTheDocument();
    expect(screen.getByRole('button', { name: 'Sign in' })).toBeInTheDocument();
    expect(screen.getByRole('button', { name: 'ThingBlock' })).toBeInTheDocument();
    expect(screen.getByRole('button', { name: /Notebook/ })).toBeInTheDocument();
    expect(screen.queryByText('Mật khẩu')).toBeNull();
    await choose('English', 'Tiếng Việt');
    expect(screen.getByLabelText('Email hoặc mã học sinh')).toBeInTheDocument();
  });

  it('tells the shell the language so the window title follows', async () => {
    const { called } = await import('../test/tauriMock');
    render(<App />);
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
    const box = document.querySelector('.te-signin') as HTMLElement;
    const words = (box.textContent ?? '').split(/\s+/).filter((w) => /\p{L}/u.test(w));
    expect(words.length).toBeLessThanOrEqual(22);
  });

  it('shares the language with the editor: written on a change, never over the editor\'s own choice at start', async () => {
    window.localStorage.clear();
    setLang('en');
    expect(window.localStorage.getItem(EDITOR_LOCALE_KEY)).toBe('en');
    setLang('vi');
    expect(window.localStorage.getItem(EDITOR_LOCALE_KEY)).toBe('vi');
    // The person picks another language from the editor's own menu; the app is restarted: the
    // shell does not write at start-up when the editor already has one.
    window.localStorage.setItem(EDITOR_LOCALE_KEY, 'en');
    vi.resetModules();
    await import('./index');
    expect(window.localStorage.getItem(EDITOR_LOCALE_KEY)).toBe('en');
    // First run (nothing stored): the shell's default is written once.
    window.localStorage.clear();
    vi.resetModules();
    await import('./index');
    expect(window.localStorage.getItem(EDITOR_LOCALE_KEY)).toBe('vi');
    expect(getLang()).toBeDefined();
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

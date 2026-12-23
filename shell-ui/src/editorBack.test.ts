import { readFileSync } from 'node:fs';
import { resolve } from 'node:path';

import { afterEach, describe, expect, it, vi } from 'vitest';

// The script the shell injects into the editor window (src-tauri/src/editor_back.js), run here in
// a DOM so its behaviour is tested, not just its text.
const SCRIPT = readFileSync(resolve(__dirname, '../../src-tauri/src/editor_back.js'), 'utf8');

function inject() {
  new Function(SCRIPT)();
}

const button = () => document.getElementById('thingedu-back-home') as HTMLButtonElement | null;

afterEach(() => {
  button()?.remove();
  delete (window as unknown as Record<string, unknown>).__TAURI_INTERNALS__;
  delete (window as unknown as Record<string, unknown>).__THINGEDU_SHELL__;
  document.documentElement.removeAttribute('data-thingedu-back');
});

describe('the way back from the editor', () => {
  it('adds one button, labelled "Màn chính" by default', () => {
    inject();
    inject(); // a second run does not add a second one
    expect(document.querySelectorAll('#thingedu-back-home')).toHaveLength(1);
    expect(button()).toHaveAttribute('aria-label', 'Màn chính');
    expect(button()?.title).toBe('Màn chính');
  });

  it('tells the page it runs in the ThingEdu app, before anything else', () => {
    const first = SCRIPT.split('\n')[0];
    new Function(first)();
    expect((window as unknown as Record<string, unknown>).__THINGEDU_SHELL__).toBe(true);
  });

  it('adds no button when the editor draws its own', () => {
    document.documentElement.setAttribute('data-thingedu-back', 'editor');
    inject();
    expect(button()).toBeNull();
    expect((window as unknown as Record<string, unknown>).__THINGEDU_SHELL__).toBe(true);
  });

  it('says "Home" when the shared language is English, and follows a change', () => {
    window.localStorage.setItem('thingblock.locale', 'en');
    inject();
    expect(button()).toHaveAttribute('aria-label', 'Home');
    window.localStorage.setItem('thingblock.locale', 'vi');
    window.dispatchEvent(new StorageEvent('storage', { key: 'thingblock.locale' }));
    expect(button()).toHaveAttribute('aria-label', 'Màn chính');
  });

  it('calls only show_home_window, and is harmless without the shell', () => {
    const invoke = vi.fn();
    (window as unknown as Record<string, unknown>).__TAURI_INTERNALS__ = { invoke };
    inject();
    button()?.click();
    expect(invoke).toHaveBeenCalledTimes(1);
    expect(invoke).toHaveBeenCalledWith('show_home_window');
    delete (window as unknown as Record<string, unknown>).__TAURI_INTERNALS__;
    expect(() => button()?.click()).not.toThrow();
  });

  // 128px clears the Settings menu of ThingBlock 0.9 with its label (vi "Cài đặt", en "Settings").
  it('sits in the empty right part of the menu bar, small, and left of the Settings menu', () => {
    inject();
    const style = button()!.style;
    expect([style.position, style.top, style.right, style.width, style.height]).toEqual([
      'fixed',
      '10px',
      '128px',
      '32px',
      '32px',
    ]);
  });
});

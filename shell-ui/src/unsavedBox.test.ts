import { readFileSync } from 'node:fs';
import { resolve } from 'node:path';

import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';

// The box the shell draws in the editor window (src-tauri/src/unsaved_question.js), run here in a
// DOM with a stand-in for the editor's save hook.
const SCRIPT = readFileSync(resolve(__dirname, '../../src-tauri/src/unsaved_question.js'), 'utf8');

type Host = { save: () => unknown };
type Win = { __TAURI_INTERNALS__?: unknown; __thingblockHost?: Host; __thingeduUnsaved?: Ask };
type Ask = { ping: (question: number) => void; remove: (question: number) => void };
const win = window as unknown as Win;

let invoke: ReturnType<typeof vi.fn>;

const draw = (question = 7, otherAccount = false) =>
  new Function(`${SCRIPT}(${JSON.stringify({ question, otherAccount })});`)();

const answers = () => invoke.mock.calls.map((call) => (call[1] as { answer: string }).answer);
const box = () => document.querySelector<HTMLDialogElement>('dialog[data-thingedu="unsaved"]');
const button = (act: string) => box()?.querySelector<HTMLButtonElement>(`[data-act="${act}"]`) ?? null;
const tick = () => new Promise((done) => setTimeout(done, 0));

const key = (target: EventTarget, init: KeyboardEventInit) => {
  const event = new KeyboardEvent('keydown', { bubbles: true, cancelable: true, ...init });
  target.dispatchEvent(event);
  return event;
};

const heard = vi.fn();
const listen = (event: Event) => heard((event as KeyboardEvent).key);

beforeEach(() => {
  invoke = vi.fn().mockResolvedValue(undefined);
  win.__TAURI_INTERNALS__ = { invoke };
  win.__thingblockHost = { save: vi.fn().mockResolvedValue('saved') };
  document.addEventListener('keydown', listen);
  heard.mockClear();
});

afterEach(() => {
  win.__thingeduUnsaved?.remove(7);
  document.removeEventListener('keydown', listen);
  document.body.innerHTML = '';
  document.title = '';
  localStorage.clear();
  delete win.__TAURI_INTERNALS__;
  delete win.__thingblockHost;
  delete win.__thingeduUnsaved;
});

describe('the "Save changes?" box', () => {
  it('has three choices, the cursor on Save, and says it is drawn', () => {
    draw();
    expect(box()?.textContent).toContain('Lưu thay đổi?');
    expect(button('discard')?.textContent).toBe('Không lưu');
    expect(button('stay')?.textContent).toBe('Huỷ');
    expect(button('save')?.textContent).toBe('Lưu');
    expect(document.activeElement).toBe(button('save'));
    expect(invoke).toHaveBeenCalledWith('editor_close_answer', { question: 7, answer: 'shown' });
  });

  it('draws its buttons bold in the font of the box', () => {
    draw();
    for (const act of ['discard', 'stay', 'save']) {
      expect(button(act)?.style.fontWeight).toBe('600');
      expect(button(act)?.style.fontFamily).toBe('inherit');
    }
  });

  it('speaks the language of the app', () => {
    localStorage.setItem('thingblock.locale', 'en');
    draw();
    expect(box()?.textContent).toContain('Save changes?');
    expect(button('discard')?.textContent).toBe('Don’t save');
    expect(button('stay')?.textContent).toBe('Cancel');
    expect(button('save')?.textContent).toBe('Save');
  });

  it('names the project as text, never as markup', () => {
    document.title = '<img src=x> — ThingBlock';
    draw();
    expect(box()?.textContent).toContain('<img src=x>');
    expect(box()?.querySelector('img')).toBeNull();
  });

  it("says when the project is the previous account's", () => {
    draw(7, true);
    expect(box()?.textContent).toContain('tài khoản đăng nhập trước');
  });

  it('without the save hook offers no Save, and puts the cursor on Cancel', () => {
    delete win.__thingblockHost;
    draw();
    expect(button('save')).toBeNull();
    expect(document.activeElement).toBe(button('stay'));
  });

  it('is drawn once', () => {
    draw();
    draw();
    expect(document.querySelectorAll('dialog[data-thingedu="unsaved"]')).toHaveLength(1);
  });

  it('answers discard and stay', () => {
    draw();
    button('discard')!.click();
    expect(answers()).toEqual(['shown', 'discard']);
    win.__thingeduUnsaved!.remove(7);
    invoke.mockClear();
    draw();
    button('stay')!.click();
    expect(answers()).toEqual(['shown', 'stay']);
    expect(box()).toBeNull();
  });

  it('Save closes only on "saved"', async () => {
    draw();
    button('save')!.click();
    await tick();
    expect(win.__thingblockHost!.save).toHaveBeenCalledTimes(1);
    expect(answers()).toEqual(['shown', 'saved']);
  });

  it.each([
    ['cancelled', () => Promise.resolve('cancelled')],
    ['failed', () => Promise.resolve('failed')],
    ['something unknown', () => Promise.resolve(undefined)],
    ['a rejection', () => Promise.reject(new Error('disk full'))],
    [
      'a throw',
      () => {
        throw new Error('broken page');
      },
    ],
  ])('Save that ends in %s keeps the window', async (_name, save) => {
    win.__thingblockHost = { save };
    draw();
    button('save')!.click();
    await tick();
    expect(answers()).toEqual(['shown', 'stay']);
    expect(box()).toBeNull();
  });

  it('can be cancelled while saving, and a save that ends later closes nothing', async () => {
    let finish = (_: string) => {};
    win.__thingblockHost = { save: () => new Promise((done) => (finish = done)) };
    draw();
    button('save')!.click();
    expect(button('save')!.disabled).toBe(true);
    expect(button('discard')!.disabled).toBe(true);
    expect(button('stay')!.disabled).toBe(false);
    button('stay')!.click();
    finish('saved');
    await tick();
    expect(answers()).toEqual(['shown', 'stay']);
  });

  it('Esc, the dialog cancel and a forced close all mean stay', () => {
    for (const leave of [
      () => key(button('save')!, { key: 'Escape' }),
      () => box()!.dispatchEvent(new Event('cancel', { cancelable: true })),
      () => box()!.dispatchEvent(new Event('close')),
    ]) {
      invoke.mockClear();
      draw();
      leave();
      expect(answers()).toEqual(['shown', 'stay']);
      expect(box()).toBeNull();
    }
  });

  it('lets no key through to the editor, Ctrl+S included', () => {
    draw();
    for (const target of [button('save')!, document.body]) {
      expect(key(target, { key: 's', metaKey: true }).defaultPrevented).toBe(true);
      expect(key(target, { key: 's', ctrlKey: true }).defaultPrevented).toBe(true);
      key(target, { key: 'Delete' });
    }
    expect(heard).not.toHaveBeenCalled();
    button('stay')!.click();
    key(document.body, { key: 'a' });
    expect(heard).toHaveBeenCalledWith('a');
  });

  it("does not block typing in the editor's own dialog, opened by the save", () => {
    let input!: HTMLInputElement;
    win.__thingblockHost = {
      save: () => {
        const dialog = document.createElement('dialog');
        input = document.createElement('input');
        dialog.appendChild(input);
        document.body.appendChild(dialog);
        dialog.setAttribute('open', '');
        return new Promise(() => {});
      },
    };
    draw();
    button('save')!.click();
    const typed = key(input, { key: 'x' });
    expect(typed.defaultPrevented).toBe(false);
    expect(heard).toHaveBeenCalledWith('x');
    key(input, { key: 'Escape' });
    expect(answers()).toEqual(['shown']);
  });

  it("steps out of the way of the editor's dialog that is already open", async () => {
    const dialog = document.createElement('dialog');
    document.body.appendChild(dialog);
    dialog.setAttribute('open', '');
    let finish = (_: string) => {};
    win.__thingblockHost = { save: () => new Promise((done) => (finish = done)) };
    draw();
    button('save')!.click();
    expect(box()!.hasAttribute('open')).toBe(false);
    expect(answers()).toEqual(['shown']);
    finish('saved');
    await tick();
    expect(answers()).toEqual(['shown', 'saved']);
  });

  it('answers a ping only while its own box is in the page', () => {
    draw();
    invoke.mockClear();
    win.__thingeduUnsaved!.ping(6);
    expect(answers()).toEqual([]);
    win.__thingeduUnsaved!.ping(7);
    expect(answers()).toEqual(['alive']);
    invoke.mockClear();
    box()!.remove();
    win.__thingeduUnsaved!.ping(7);
    expect(answers()).toEqual([]);
  });

  it('is removed by the shell without answering', () => {
    draw();
    invoke.mockClear();
    win.__thingeduUnsaved!.remove(7);
    expect(box()).toBeNull();
    expect(answers()).toEqual([]);
  });

  it('uses no eval, no markup from strings and no handler attribute', () => {
    expect(SCRIPT).not.toMatch(/\beval\(|new Function|innerHTML|setAttribute\('on|\bon[a-z]+="/);
  });
});

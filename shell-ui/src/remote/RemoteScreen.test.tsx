import { act, fireEvent, render, screen, within } from '@testing-library/react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';

import { App } from '../App';
import { setLang } from '../i18n';
import { FakeLink } from '../test/fakeLink';
import { called, emit, handlers } from '../test/tauriMock';

const adult = { state: 'signed_in', kind: 'adult', displayName: 'Cô Lan', remembered: true };

const run = (ms: number) => act(() => vi.advanceTimersByTimeAsync(ms));
const side = () => within(screen.getByRole('complementary'));
const click = async (el: Element) => {
  fireEvent.click(el);
  await run(1);
};
const button = (name: string | RegExp) => screen.getByRole('button', { name });
const key = (type: 'keyDown' | 'keyUp', code: string, extra: object = {}) =>
  fireEvent[type](document.body, { code, key: code, ...extra });
/** jsdom has no PointerEvent: a MouseEvent carrying the pointer's fields. */
function pointer(el: Element, type: string, extra: { button?: number; buttons?: number; ctrlKey?: boolean } = {}) {
  const event = new MouseEvent(type, { bubbles: true, cancelable: true, button: 0, buttons: 1, ...extra });
  Object.defineProperty(event, 'pointerId', { value: 7 });
  act(() => void el.dispatchEvent(event));
}

const STILL = { 1: 0, 2: 0, 3: 0, 4: 0 };
const FORWARD = { 1: 40, 2: 40, 3: 0, 4: 0 };

async function openRemote(extra: object = {}) {
  handlers.set('identity_state', () => ({ ...adult, ...extra }));
  handlers.set('shell_capabilities', () => ({ devices: false, notebook: true, pair: 'test' }));
  render(<App />);
  await run(1);
  await click(side().getByRole('button', { name: 'Thing Remote' }));
}

/** On the driving screen, connected to the fake robot, with `W` held and the robot moving. */
async function driving(extra: object = {}) {
  await openRemote(extra);
  await click(button('Tìm robot'));
  await click(button(/ThingBot-7A2C/));
  await run(400);
  expect(screen.getByText('Đã nối · ThingBot-7A2C')).toBeInTheDocument();
  const link = FakeLink.last;
  key('keyDown', 'KeyW', { key: 'ư' });
  await run(200);
  expect(link.state()).toEqual(FORWARD);
  return { link, from: link.sent.length };
}

/** All four motors told to stop, more than once, and nothing turning at the end. */
async function expectStopped(link: FakeLink, from: number) {
  await run(400);
  expect(link.stops(from)).toBeGreaterThanOrEqual(3);
  expect(link.state()).toEqual(STILL);
}

beforeEach(() => {
  vi.useFakeTimers();
  FakeLink.reset();
  vi.stubGlobal('WebSocket', FakeLink);
});

afterEach(() => {
  vi.unstubAllGlobals();
  vi.restoreAllMocks();
  setLang('vi');
});

describe('screens', () => {
  it('pick, search, cancel', async () => {
    await openRemote();
    expect(screen.getByRole('heading', { name: 'Chọn robot để lái' })).toBeInTheDocument();
    expect(screen.getByText('Chưa nối')).toBeInTheDocument();
    expect(FakeLink.all).toHaveLength(0);
    await click(button('Tìm robot'));
    expect(screen.getByText('Đang tìm robot…')).toBeInTheDocument();
    expect(button(/ThingBot-7A2C/)).toHaveTextContent('Sóng gần');
    await click(button('Huỷ'));
    expect(screen.getByRole('heading', { name: 'Chọn robot để lái' })).toBeInTheDocument();
    expect(FakeLink.last.closed).toBe(true);
  });

  it.each([
    ['no robot', { robots: [] }, 'Chưa thấy robot'],
    ['no adapter', { scanError: 'no BLE adapter available' }, 'Bluetooth đang tắt'],
    // The words of the pinned link (052ac35) when macOS was told "Don't Allow".
    [
      'permission refused',
      { scanError: 'ble error: Bluetooth permission was denied: allow ThingBlock under System Settings > Privacy & Security > Bluetooth' },
      'Chưa được dùng Bluetooth',
    ],
    ['no link', { open: false }, 'Bộ nạp robot chưa chạy'],
  ])('%s', async (_, setup, title) => {
    Object.assign(FakeLink.setup, setup);
    await openRemote();
    await click(button('Tìm robot'));
    await run(16_000);
    expect(screen.getByRole('heading', { name: title })).toBeInTheDocument();
  });

  it('no Live mode: says how to load it and opens ThingBlock', async () => {
    FakeLink.setup.live = false;
    await openRemote();
    await click(button('Tìm robot'));
    await click(button(/ThingBot-7A2C/));
    expect(screen.getByText('Đang nối với ThingBot-7A2C…')).toBeInTheDocument();
    await run(5100);
    expect(screen.getByRole('heading', { name: 'Robot chưa có chế độ lái trực tiếp' })).toBeInTheDocument();
    await click(button('Mở ThingBlock'));
    expect(called('open_editor')).toHaveLength(1);
  });

  it('lost: warns that it may still be moving, offers to reconnect or choose another', async () => {
    const { link } = await driving();
    act(() => link.emit('', 'disconnected', { deviceId: 'r1' }));
    expect(screen.getByRole('alert')).toHaveTextContent('Mất kết nối với robot');
    expect(screen.getByText('Robot có thể vẫn đang chạy. Nhấc xe lên hoặc tắt nguồn xe.')).toBeInTheDocument();
    expect(button('Chọn robot khác')).toBeInTheDocument();
    await click(button('Nối lại'));
    await run(500);
    expect(screen.getByText('Đã nối · ThingBot-7A2C')).toBeInTheDocument();
    expect(FakeLink.last.state()).toEqual(STILL);
  });

  it('wheel setup is kept and used', async () => {
    await driving();
    key('keyUp', 'KeyW');
    await click(button('Cài bánh xe'));
    fireEvent.change(screen.getByLabelText('Bánh trái'), { target: { value: '3' } });
    fireEvent.change(screen.getByLabelText('Đảo chiều'), { target: { value: 'right' } });
    await click(button('Xong'));
    key('keyDown', 'ArrowUp');
    await run(100);
    expect(FakeLink.last.state()).toEqual({ 1: 0, 2: -40, 3: 40, 4: 0 });
    expect(JSON.parse(window.localStorage.getItem('thingedu.remote.wheels')!)).toEqual({ left: 3, right: 2, invert: 'right' });
  });

  it('a session kept without a network can drive; an editor window is mentioned', async () => {
    handlers.set('editor_is_open', () => true);
    await openRemote({ state: 'offline' });
    expect(screen.getByText('ThingBlock đang mở. Nếu đang nối robot ở đó, hãy ngắt trước.')).toBeInTheDocument();
  });

  it('is in English too', async () => {
    setLang('en');
    await openRemote();
    expect(screen.getByRole('button', { name: 'Find robot' })).toBeInTheDocument();
  });
});

describe('keys and buttons', () => {
  it('arrows and WASD drive; releasing stops at once', async () => {
    const { link, from } = await driving();
    key('keyUp', 'KeyW', { key: 'ư' });
    expect(link.stops(from)).toBeGreaterThanOrEqual(1);
    await expectStopped(link, from);
    key('keyDown', 'ArrowLeft');
    expect(link.state()).toMatchObject({ 1: -40, 2: 40 });
  });

  it('a held key repeats without extra writes and without re-starting after a stop', async () => {
    const { link } = await driving();
    act(() => void window.dispatchEvent(new Event('blur')));
    await run(300);
    const from = link.sent.length;
    for (let i = 0; i < 20; i++) key('keyDown', 'KeyW', { repeat: true });
    await run(100);
    expect(link.motors(from).every(([, v]) => v === 0)).toBe(true);
    // A key-up lost with the focus does not leave anything stuck: a fresh press works.
    key('keyDown', 'KeyW');
    expect(link.state()).toEqual(FORWARD);
  });

  it('several keys at once', async () => {
    const { link } = await driving();
    key('keyDown', 'KeyD');
    expect(link.state()).toMatchObject({ 1: 40, 2: 0 });
    key('keyDown', 'KeyA');
    expect(link.state()).toMatchObject({ 1: 40, 2: 40 });
    key('keyUp', 'KeyW');
    expect(link.state()).toEqual(STILL);
    key('keyUp', 'KeyA');
    expect(link.state()).toMatchObject({ 1: 40, 2: -40 });
  });

  it('a key held before the robot was connected does not start it', async () => {
    await openRemote();
    key('keyDown', 'KeyW');
    await click(button('Tìm robot'));
    await click(button(/ThingBot-7A2C/));
    await run(400);
    key('keyDown', 'KeyW', { repeat: true });
    await run(200);
    expect(FakeLink.last.state()).toEqual(STILL);
  });

  it('Space stops, does not press the focused button, and holds everything off', async () => {
    const { link, from } = await driving();
    button('Ngắt kết nối').focus();
    expect(key('keyDown', 'Space')).toBe(false); // default prevented
    key('keyDown', 'KeyS');
    await expectStopped(link, from);
    expect(key('keyUp', 'Space')).toBe(false);
    key('keyDown', 'KeyS');
    expect(link.state()).toMatchObject({ 1: -40, 2: -40 });
  });

  it('arrow keys do not move the speed slider', async () => {
    await driving();
    screen.getByRole('slider').focus();
    expect(fireEvent.keyDown(screen.getByRole('slider'), { code: 'ArrowRight', key: 'ArrowRight' })).toBe(false);
  });

  it('the slider sets the speed', async () => {
    const { link } = await driving();
    fireEvent.change(screen.getByRole('slider'), { target: { value: '100' } });
    expect(link.state()).toEqual({ 1: 100, 2: 100, 3: 0, 4: 0 });
  });

  it.each(['pointerup', 'pointercancel', 'lostpointercapture'])('a pad drives while held; %s stops', async (end) => {
    const { link } = await driving();
    key('keyUp', 'KeyW');
    const pad = button('Lùi');
    pointer(pad, 'pointerdown');
    await run(600);
    expect(link.state()).toMatchObject({ 1: -40, 2: -40 });
    expect(pad).toHaveAttribute('aria-pressed', 'true');
    const from = link.sent.length;
    pointer(pad, end);
    await expectStopped(link, from);
    expect(pad).toHaveAttribute('aria-pressed', 'false');
  });

  it('a release nobody reported is seen on the next move; a right or ctrl click never drives', async () => {
    const { link } = await driving();
    key('keyUp', 'KeyW');
    const pad = button('Tiến');
    pointer(pad, 'pointerdown', { button: 2 });
    pointer(pad, 'pointerdown', { ctrlKey: true });
    expect(link.state()).toEqual(STILL);
    pointer(pad, 'pointerdown');
    pointer(pad, 'pointermove', { buttons: 0 });
    expect(link.state()).toEqual(STILL);
  });

  it('the DỪNG button stops, even with a key still down', async () => {
    const { link, from } = await driving();
    pointer(button('DỪNG'), 'pointerdown');
    await expectStopped(link, from);
  });
});

describe('everything that takes the controls away stops the robot', () => {
  const cases: Array<[string, () => void]> = [
    ['the window loses focus', () => act(() => void window.dispatchEvent(new Event('blur')))],
    [
      'the window is hidden or minimised',
      () => {
        vi.spyOn(document, 'visibilityState', 'get').mockReturnValue('hidden');
        act(() => void document.dispatchEvent(new Event('visibilitychange')));
      },
    ],
    ['Cmd is pressed', () => void key('keyDown', 'MetaLeft', { metaKey: true })],
    ['Ctrl is pressed', () => void key('keyDown', 'ControlLeft', { ctrlKey: true })],
    ['Alt is pressed', () => void key('keyDown', 'AltLeft', { altKey: true })],
    ['the context menu opens', () => void fireEvent.contextMenu(document.body)],
    ['a box opens (wheel setup)', () => void fireEvent.click(button('Cài bánh xe'))],
    ['Ngắt kết nối', () => void fireEvent.click(button('Ngắt kết nối'))],
    ['Esc leaves the screen', () => void fireEvent.keyDown(window, { key: 'Escape', code: 'Escape' })],
    ['the sidebar goes home', () => void fireEvent.click(side().getByRole('button', { name: 'Trang chủ' }))],
    ['the account screen is opened', () => void fireEvent.click(side().getByRole('button', { name: 'Tài khoản' }))],
    ['ThingBlock is opened', () => void fireEvent.click(side().getByRole('button', { name: 'ThingBlock' }))],
    ['Thing Notebook is opened', () => void fireEvent.click(side().getByRole('button', { name: 'Thing Notebook' }))],
    ['the session runs out', () => act(() => emit('identity://changed', { state: 'expired', remembered: false }))],
    ['the person is signed out', () => act(() => emit('identity://changed', { state: 'guest', remembered: false }))],
    ['the shell says so (window lost the keyboard, menu opened)', () => act(() => emit('shell://remote-stop', false))],
    ['the page goes away', () => act(() => void window.dispatchEvent(new Event('pagehide')))],
    ['the page is unloaded', () => act(() => void window.dispatchEvent(new Event('beforeunload')))],
  ];

  it.each(cases)('%s', async (_, happen) => {
    const { link, from } = await driving();
    happen();
    await expectStopped(link, from);
  });

  it('a box on screen ignores the drive keys', async () => {
    const { link } = await driving();
    await click(button('Cài bánh xe'));
    await run(300);
    key('keyDown', 'ArrowUp');
    await run(100);
    expect(link.state()).toEqual(STILL);
  });

  it('leaving disconnects, after the stops', async () => {
    const { link, from } = await driving();
    await click(side().getByRole('button', { name: 'Trang chủ' }));
    await run(2000);
    expect(link.sent.at(-1)?.type).toBe('disconnect');
    expect(link.closed).toBe(true);
    expect(link.stops(from)).toBeGreaterThanOrEqual(3);
  });

  it('a quit: the stops are written before the shell is answered', async () => {
    const { link, from } = await driving();
    let stopsAtAnswer = 0;
    handlers.set('remote_stopped', () => (stopsAtAnswer = link.stops(from)));
    act(() => emit('shell://remote-stop', true));
    await run(10);
    expect(called('remote_stopped')).toHaveLength(1);
    expect(stopsAtAnswer).toBeGreaterThanOrEqual(3);
  });

  it('a quit with no robot is answered at once, from any screen', async () => {
    handlers.set('identity_state', () => adult);
    render(<App />);
    await run(1);
    act(() => emit('shell://remote-stop', true));
    await run(1);
    expect(called('remote_stopped')).toHaveLength(1);
  });

  it('signing out: the robot is stopped before the programming window is asked to close', async () => {
    const { link, from } = await driving();
    let stopsAtClose = 0;
    handlers.set('close_editor_for_sign_out', () => {
      stopsAtClose = link.stops(from);
      return false;
    });
    await click(side().getByRole('button', { name: 'Tài khoản' }));
    await click(button(/Đăng xuất/));
    await click(within(screen.getByRole('alertdialog')).getByRole('button', { name: 'Đăng xuất' }));
    await run(1000);
    expect(called('close_editor_for_sign_out')).toHaveLength(1);
    expect(stopsAtClose).toBeGreaterThanOrEqual(3);
  });
});

describe('sign-in', () => {
  it('there is no way to the screen without one', async () => {
    render(<App />);
    await run(10);
    expect(screen.queryByRole('button', { name: /Thing Remote/ })).toBeNull();
    expect(screen.queryByRole('button', { name: 'Tìm robot' })).toBeNull();
  });
});

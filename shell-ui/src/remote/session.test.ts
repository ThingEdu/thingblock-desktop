import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';

import { FakeLink } from '../test/fakeLink';
import { LINK_URL } from './link';
import { KEEPALIVE_MS, STOP_DRAIN_TICKS, TICK_MS } from './loop';
import { CONNECT_MS, FLUSH_MS, HANDSHAKE_MS, RemoteSession, SCAN_MS, stopRobots } from './session';

const robot = { id: 'r1', name: 'ThingBot-7A2C', near: true };
const run = (ms: number) => vi.advanceTimersByTimeAsync(ms);
const sessions: RemoteSession[] = [];

function make() {
  const s = new RemoteSession((url) => new FakeLink(url));
  sessions.push(s);
  return s;
}

/** A connected session whose stops of the connection itself are over. */
async function ready() {
  const s = make();
  void s.connect(robot);
  await run(TICK_MS * (STOP_DRAIN_TICKS + 1));
  expect(s.snapshot().phase).toBe('ready');
  return { s, link: FakeLink.last };
}

/** Keeps the input alive the way the screen does. */
async function hold(s: RemoteSession, ms: number) {
  for (let at = 0; at < ms; at += 100) {
    s.beat();
    await run(100);
  }
}

beforeEach(() => {
  vi.useFakeTimers();
  FakeLink.reset();
});

afterEach(async () => {
  const gone = Promise.all(sessions.splice(0).map((s) => s.dispose()));
  await run(5000);
  await gone;
});

describe('finding and connecting', () => {
  it('scans the local link for ThingBot only and lists what it sees', async () => {
    const s = make();
    void s.search();
    await run(1);
    expect(FakeLink.last.url).toBe(LINK_URL);
    expect(FakeLink.last.sent[0]).toMatchObject({ type: 'scan', payload: { services: ['aa700001-8f6a-4e2c-b369-4060e0bb33aa'] } });
    expect(s.snapshot()).toMatchObject({ phase: 'scanning', robots: [robot] });
    await run(SCAN_MS);
    expect(s.snapshot().phase).toBe('list');
    expect(FakeLink.last.sent.at(-1)).toMatchObject({ type: 'cancel', id: FakeLink.last.sent[0].id });
  });

  it('a new search cancels the one before', async () => {
    const s = make();
    void s.search();
    await run(1);
    const first = FakeLink.last.sent[0].id;
    void s.search();
    await run(1);
    expect(FakeLink.last.sent.filter((m) => m.type === 'cancel').map((m) => m.id)).toEqual([first]);
  });

  it.each([
    ['no robot', { robots: [] }, 'none'],
    ['the link has no adapter', { scanError: 'ble error: no BLE adapter available' }, 'btoff'],
    ['another scan failure', { scanError: 'boom' }, 'none'],
    ['the link is not running', { open: false }, 'nolink'],
  ])('%s', async (_, setup, phase) => {
    Object.assign(FakeLink.setup, setup);
    const s = make();
    void s.search();
    await run(SCAN_MS + 1);
    expect(s.snapshot().phase).toBe(phase);
  });

  it('shakes hands [1,6], then stops all four motors in case it was still running', async () => {
    const { link } = await ready();
    expect(link.sent.map((m) => m.type).slice(0, 3)).toEqual(['connect', 'subscribe', 'write']);
    expect(link.sent[2].payload).toMatchObject({ data: btoa('\x01\x06'), withResponse: false });
    expect(link.stops()).toBeGreaterThanOrEqual(STOP_DRAIN_TICKS);
    expect(link.motors().every(([, v]) => v === 0)).toBe(true);
  });

  it('no answer to the handshake in 5 s means no Live mode, and the board is let go', async () => {
    FakeLink.setup.live = false;
    const s = make();
    void s.connect(robot);
    await run(HANDSHAKE_MS - 1);
    expect(s.snapshot().phase).toBe('linking');
    await run(2);
    expect(s.snapshot().phase).toBe('nofw');
    expect(FakeLink.last.closed).toBe(true);
  });

  it('a refused connect is "not found"', async () => {
    FakeLink.setup.connect = false;
    const s = make();
    void s.connect(robot);
    await run(CONNECT_MS);
    expect(s.snapshot().phase).toBe('none');
  });

  it('cancel while connecting closes the socket and stays cancelled', async () => {
    const s = make();
    void s.connect(robot);
    s.cancel();
    await run(HANDSHAKE_MS * 2);
    expect(s.snapshot().phase).toBe('idle');
    expect(FakeLink.last.closed).toBe(true);
  });
});

describe('driving', () => {
  it('writes at once on a press, then only every 500 ms while nothing changes', async () => {
    const { s, link } = await ready();
    const from = link.sent.length;
    s.press('key:KeyW', 'up');
    expect(link.motors(from)).toEqual([[1, 40], [2, 40]]);
    const after = link.sent.length;
    await hold(s, KEEPALIVE_MS * 4);
    const again = link.motors(after);
    expect(again.length).toBeGreaterThanOrEqual(12);
    expect(again.length).toBeLessThanOrEqual(20);
    expect(link.state()).toEqual({ 1: 40, 2: 40, 3: 0, 4: 0 });
  });

  it('release stops all four at once, and again on the next ticks', async () => {
    const { s, link } = await ready();
    s.press('key:KeyW', 'up');
    const from = link.sent.length;
    s.release('key:KeyW');
    expect(link.stops(from)).toBe(1);
    await run(TICK_MS * STOP_DRAIN_TICKS);
    expect(link.stops(from)).toBeGreaterThanOrEqual(1 + STOP_DRAIN_TICKS);
    expect(link.motors(from).every(([, v]) => v === 0)).toBe(true);
  });

  it('a press during the repeated stop wins: no stale zero afterwards', async () => {
    const { s, link } = await ready();
    s.press('a', 'up');
    s.release('a');
    s.press('a', 'up');
    await hold(s, 200);
    expect(link.state()).toEqual({ 1: 40, 2: 40, 3: 0, 4: 0 });
  });

  it('several keys: one of two for the same direction can be let go; opposites stop', async () => {
    const { s, link } = await ready();
    s.press('key:KeyW', 'up');
    s.press('key:ArrowUp', 'up');
    s.release('key:KeyW');
    expect(link.state()).toMatchObject({ 1: 40, 2: 40 });
    s.press('key:KeyS', 'down');
    expect(link.state()).toEqual({ 1: 0, 2: 0, 3: 0, 4: 0 });
    s.release('key:KeyS');
    expect(link.state()).toMatchObject({ 1: 40, 2: 40 });
  });

  it('keeps the speed in 20..100 and applies it to what is held', async () => {
    const { s, link } = await ready();
    expect(s.snapshot().speed).toBe(40);
    s.press('a', 'up');
    s.setSpeed(5300);
    expect(link.state()).toMatchObject({ 1: 100, 2: 100 });
    s.setSpeed(1);
    expect(link.state()).toMatchObject({ 1: 20, 2: 20 });
  });

  it('watchdog: a screen that stops reporting in gets the robot stopped and the keys forgotten', async () => {
    const { s, link } = await ready();
    s.press('a', 'up');
    await run(450);
    expect(link.state()).toEqual({ 1: 0, 2: 0, 3: 0, 4: 0 });
    expect(s.snapshot().held.size).toBe(0);
    await hold(s, KEEPALIVE_MS * 2);
    expect(link.state()).toEqual({ 1: 0, 2: 0, 3: 0, 4: 0 });
  });

  it('watchdog: a tick that comes far too late (sleep, frozen page) stops instead of going on', async () => {
    const { s, link } = await ready();
    s.press('a', 'up');
    vi.setSystemTime(Date.now() + 5000);
    s.beat();
    await run(TICK_MS);
    expect(link.state()).toEqual({ 1: 0, 2: 0, 3: 0, 4: 0 });
    expect(s.snapshot().held.size).toBe(0);
  });

  it('the stop key holds everything off while it is down', async () => {
    const { s, link } = await ready();
    s.press('a', 'up');
    s.brake(true);
    s.press('b', 'left');
    expect(link.state()).toEqual({ 1: 0, 2: 0, 3: 0, 4: 0 });
    s.brake(false);
    s.press('b', 'left');
    expect(link.state()).toMatchObject({ 1: -40, 2: 40 });
  });

  it('changing the wheels stops first, all four', async () => {
    const { s, link } = await ready();
    s.press('a', 'up');
    const from = link.sent.length;
    s.setWheels({ left: 3, right: 4, invert: 'none' });
    expect(link.stops(from)).toBe(1);
  });
});

describe('losing the robot', () => {
  it.each([
    ['the robot disconnects', (l: FakeLink) => l.emit('', 'disconnected', { deviceId: 'r1' })],
    ['the link goes away', (l: FakeLink) => l.onclose?.({})],
  ])('%s: says so, holds nothing, writes nothing more', async (_, happen) => {
    const { s, link } = await ready();
    s.press('a', 'up');
    happen(link);
    await run(1);
    expect(s.snapshot()).toMatchObject({ phase: 'lost', robot });
    expect(s.snapshot().held.size).toBe(0);
    const from = link.sent.length;
    s.press('a', 'up');
    await run(KEEPALIVE_MS * 2);
    expect(link.sent.length).toBe(from);
  });

  it('a refused write counts as lost', async () => {
    const { s } = await ready();
    FakeLink.setup.failWrites = true;
    s.press('a', 'up');
    await run(1);
    expect(s.snapshot().phase).toBe('lost');
  });

  it('reconnect scans for that robot, connects and stops it', async () => {
    const { s, link } = await ready();
    link.emit('', 'disconnected', { deviceId: 'r1' });
    void s.reconnect();
    await run(300);
    expect(s.snapshot().phase).toBe('ready');
    expect(FakeLink.last).not.toBe(link);
    expect(FakeLink.last.stops()).toBeGreaterThanOrEqual(STOP_DRAIN_TICKS);
  });

  it('reconnect to a robot that does not show up ends as "not found"', async () => {
    const { s, link } = await ready();
    link.emit('', 'disconnected', { deviceId: 'r1' });
    FakeLink.setup.robots = [];
    void s.reconnect();
    await run(SCAN_MS + 1);
    expect(s.snapshot().phase).toBe('none');
  });
});

describe('letting go', () => {
  it('flush sends several rounds of stops before it returns to the caller', async () => {
    const { s, link } = await ready();
    s.press('a', 'up');
    const from = link.sent.length;
    const done = stopRobots();
    // All of them are on the socket before anything is waited for.
    expect(link.stops(from)).toBeGreaterThanOrEqual(4);
    await run(1);
    await done;
    expect(link.state()).toEqual({ 1: 0, 2: 0, 3: 0, 4: 0 });
    expect(s.snapshot().held.size).toBe(0);
  });

  it('a link that never answers does not hold a quit for more than the limit', async () => {
    const { s } = await ready();
    FakeLink.setup.ackWrites = false;
    s.press('a', 'up');
    let done = false;
    void stopRobots().then(() => (done = true));
    await run(FLUSH_MS - 1);
    expect(done).toBe(false);
    await run(2);
    expect(done).toBe(true);
  });

  it('disconnect: stops first, disconnects after, then closes', async () => {
    const { s, link } = await ready();
    s.press('a', 'up');
    const from = link.sent.length;
    const gone = s.disconnect();
    await run(2000);
    await gone;
    const types = link.sent.slice(from).map((m) => m.type);
    expect(types.indexOf('disconnect')).toBe(types.length - 1);
    expect(link.stops(from)).toBeGreaterThanOrEqual(4);
    expect(link.closed).toBe(true);
    expect(s.snapshot().phase).toBe('idle');
  });

  it('dispose stops before it returns, and nothing can drive afterwards', async () => {
    const { s, link } = await ready();
    s.press('a', 'up');
    const from = link.sent.length;
    const gone = s.dispose();
    expect(link.stops(from)).toBeGreaterThanOrEqual(3);
    s.press('a', 'up');
    await run(2000);
    await gone;
    expect(link.motors(from).every(([, v]) => v === 0)).toBe(true);
    expect(link.sent.at(-1)?.type).toBe('disconnect');
    expect(link.closed).toBe(true);
  });
});

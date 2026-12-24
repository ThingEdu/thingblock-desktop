import { beforeEach, describe, expect, it } from 'vitest';

import { DEFAULT_WHEELS, KEY_DIRS, loadWheels, mix, saveWheels, vector, withMotor } from './drive';
import { areYouThere, clampSpeed, Deframer, motorPacket } from './protocol';

describe('frames', () => {
  it('are [length, command, arguments]', () => {
    expect(areYouThere()).toEqual([1, 6]);
    expect(motorPacket(2, 40)).toEqual([3, 101, 2, 40]);
    expect(motorPacket(1, -40)).toEqual([3, 101, 1, 216]);
  });

  it('never carry a speed outside -100..100 (5300 would otherwise turn the wheel backwards)', () => {
    expect([5300, -5300, 100.4, Number.NaN, Infinity].map(clampSpeed)).toEqual([100, -100, 100, 0, 0]);
    expect(motorPacket(1, 5300)).toEqual([3, 101, 1, 100]);
    expect(motorPacket(1, -101)).toEqual([3, 101, 1, 156]);
  });

  it('are put together again from pieces, past a stray byte', () => {
    const d = new Deframer();
    expect(d.push([0, 2, 6])).toEqual([]);
    expect(d.push([0, 2, 6, 0])).toEqual([{ id: 6, data: [0] }, { id: 6, data: [0] }]);
  });
});

describe('keys and wheels', () => {
  beforeEach(() => window.localStorage.clear());

  it('reads the physical key, so Telex cannot break WASD', () => {
    expect(['KeyW', 'KeyA', 'KeyS', 'KeyD'].map((c) => KEY_DIRS[c])).toEqual(['up', 'left', 'down', 'right']);
    expect(KEY_DIRS.w).toBeUndefined();
  });

  it('mixes two wheels; opposite keys cancel; motors 3 and 4 stay still', () => {
    const run = (...dirs: Parameters<typeof vector>[0] extends Iterable<infer D> ? D[] : never) =>
      mix(vector(dirs), DEFAULT_WHEELS, 50);
    expect(run('up')).toEqual({ 1: 50, 2: 50, 3: 0, 4: 0 });
    expect(run('down')).toEqual({ 1: -50, 2: -50, 3: 0, 4: 0 });
    expect(run('left')).toEqual({ 1: -50, 2: 50, 3: 0, 4: 0 });
    expect(run('right')).toEqual({ 1: 50, 2: -50, 3: 0, 4: 0 });
    expect(run('up', 'right')).toEqual({ 1: 50, 2: 0, 3: 0, 4: 0 });
    expect(run('up', 'down')).toEqual({ 1: 0, 2: 0, 3: 0, 4: 0 });
  });

  it('follows the wheel setup', () => {
    expect(mix({ x: 0, y: 1 }, { left: 3, right: 4, invert: 'right' }, 60)).toEqual({ 1: 0, 2: 0, 3: 60, 4: -60 });
    expect(mix({ x: 0, y: 1 }, { left: 1, right: 2, invert: 'both' }, 60)).toMatchObject({ 1: -60, 2: -60 });
    expect(mix({ x: 0, y: 1 }, DEFAULT_WHEELS, 900)).toMatchObject({ 1: 100, 2: 100 });
  });

  it('keeps the wheels on two different motors and remembers them', () => {
    expect(withMotor(DEFAULT_WHEELS, 'left', 2)).toEqual({ left: 2, right: 1, invert: 'none' });
    saveWheels({ left: 3, right: 4, invert: 'left' });
    expect(loadWheels()).toEqual({ left: 3, right: 4, invert: 'left' });
    window.localStorage.setItem('thingedu.remote.wheels', '{"left":1,"right":1,"invert":"none"}');
    expect(loadWheels()).toEqual(DEFAULT_WHEELS);
    window.localStorage.setItem('thingedu.remote.wheels', 'nonsense');
    expect(loadWheels()).toEqual(DEFAULT_WHEELS);
  });
});

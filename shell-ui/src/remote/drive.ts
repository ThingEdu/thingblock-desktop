// What the keys and buttons mean, and which motors that moves.

import { clampSpeed, MOTORS, type MotorId } from './protocol';

export type Dir = 'up' | 'down' | 'left' | 'right';

/** By `event.code`, the physical key: a Vietnamese input method changes `event.key`, not this. */
export const KEY_DIRS: Readonly<Record<string, Dir>> = {
  ArrowUp: 'up',
  KeyW: 'up',
  ArrowDown: 'down',
  KeyS: 'down',
  ArrowLeft: 'left',
  KeyA: 'left',
  ArrowRight: 'right',
  KeyD: 'right',
};

export const SPEED_MIN = 20;
export const SPEED_MAX = 100;
export const SPEED_STEP = 5;
/** Low on purpose: a robot on a table has little room. Not remembered between visits. */
export const SPEED_DEFAULT = 40;

export type Invert = 'none' | 'left' | 'right' | 'both';

export interface Wheels {
  left: MotorId;
  right: MotorId;
  invert: Invert;
}

export const DEFAULT_WHEELS: Wheels = { left: 1, right: 2, invert: 'none' };

export type Speeds = Record<MotorId, number>;
export const stopped = (): Speeds => ({ 1: 0, 2: 0, 3: 0, 4: 0 });

/** `x` right is +1, `y` forward is +1. Opposite directions cancel. */
export function vector(dirs: Iterable<Dir>): { x: number; y: number } {
  const held = new Set(dirs);
  return {
    x: Number(held.has('right')) - Number(held.has('left')),
    y: Number(held.has('up')) - Number(held.has('down')),
  };
}

/** Two-wheel mix; a motor that is not a wheel stays at 0. */
export function mix({ x, y }: { x: number; y: number }, wheels: Wheels, speed: number): Speeds {
  const top = clampSpeed(Math.max(0, speed));
  const left = y + x;
  const right = y - x;
  const scale = top / Math.max(Math.abs(left), Math.abs(right), 1);
  const out = stopped();
  const flip = (side: 'left' | 'right') => (wheels.invert === side || wheels.invert === 'both' ? -1 : 1);
  out[wheels.left] = clampSpeed(left * scale * flip('left'));
  out[wheels.right] = clampSpeed(right * scale * flip('right'));
  return out;
}

/** Choosing the other wheel's motor swaps the two: both wheels on one motor is never kept. */
export function withMotor(wheels: Wheels, side: 'left' | 'right', motor: MotorId): Wheels {
  const other = side === 'left' ? 'right' : 'left';
  const swapped = wheels[other] === motor ? { [other]: wheels[side] } : {};
  return { ...wheels, ...swapped, [side]: motor };
}

const STORAGE_KEY = 'thingedu.remote.wheels';

export function loadWheels(): Wheels {
  try {
    const saved = JSON.parse(window.localStorage.getItem(STORAGE_KEY) ?? 'null') as Partial<Wheels> | null;
    if (
      saved &&
      MOTORS.includes(saved.left as MotorId) &&
      MOTORS.includes(saved.right as MotorId) &&
      saved.left !== saved.right &&
      ['none', 'left', 'right', 'both'].includes(saved.invert as string)
    ) {
      return { left: saved.left!, right: saved.right!, invert: saved.invert! };
    }
  } catch {
    // Unreadable or no storage: the usual wiring.
  }
  return DEFAULT_WHEELS;
}

export function saveWheels(wheels: Wheels): void {
  try {
    window.localStorage.setItem(STORAGE_KEY, JSON.stringify(wheels));
  } catch {
    // Not kept for next time; still applies now.
  }
}

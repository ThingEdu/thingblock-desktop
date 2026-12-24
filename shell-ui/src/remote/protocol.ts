// The part of the ThingBot Live mode protocol Thing Remote needs. Ported from the protocol core of
// ThingEdu's thingbot-remote (see THIRD-PARTY-NOTICES.md).

export const SERVICE_UUID = 'aa700001-8f6a-4e2c-b369-4060e0bb33aa';
/** Written to by the app. */
export const RX_UUID = 'aa700002-8f6a-4e2c-b369-4060e0bb33aa';
/** Notifies the app. */
export const TX_UUID = 'aa700003-8f6a-4e2c-b369-4060e0bb33aa';

const CMD_ARE_YOU_THERE = 6;
const CMD_DC_WRITE = 101;
export const REPORT_I_AM_HERE = 6;

export type MotorId = 1 | 2 | 3 | 4;
export const MOTORS: readonly MotorId[] = [1, 2, 3, 4];
export const MAX_SPEED = 100;

/** Rounded and kept in -100..100; anything that is not a number is a stop. */
export function clampSpeed(speed: number): number {
  if (!Number.isFinite(speed)) return 0;
  return Math.max(-MAX_SPEED, Math.min(MAX_SPEED, Math.round(speed))) || 0;
}

/** A packet: `[len, cmd, ...args]`, `len` counting the command byte. */
function frame(cmd: number, ...args: number[]): number[] {
  return [1 + args.length, cmd, ...args];
}

export const areYouThere = (): number[] => frame(CMD_ARE_YOU_THERE);

/** The speed goes as one two's-complement byte. */
export const motorPacket = (motor: MotorId, speed: number): number[] =>
  frame(CMD_DC_WRITE, motor, clampSpeed(speed) & 0xff);

export const toBase64 = (bytes: number[]): string => btoa(String.fromCharCode(...bytes));
export const fromBase64 = (data: string): number[] => Array.from(atob(data), (c) => c.charCodeAt(0));

export interface Report {
  id: number;
  data: number[];
}

/** Longest packet accepted, so one stray length byte cannot swallow the real packets after it. */
const MAX_FRAME_LEN = 32;

/** Collects notified bytes and cuts them by the length field. */
export class Deframer {
  private buf: number[] = [];

  push(bytes: number[]): Report[] {
    this.buf.push(...bytes);
    const out: Report[] = [];
    while (this.buf.length >= 2) {
      const len = this.buf[0];
      if (len < 1 || len > MAX_FRAME_LEN) {
        this.buf.shift();
        continue;
      }
      if (this.buf.length < 1 + len) break;
      const packet = this.buf.splice(0, 1 + len);
      out.push({ id: packet[1], data: packet.slice(2) });
    }
    return out;
  }
}

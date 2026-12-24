import type { SocketLike } from '../remote/link';
import { motorPacket, toBase64, TX_UUID, type MotorId } from '../remote/protocol';

export interface Sent {
  id: string;
  type: string;
  payload: Record<string, string>;
}

/** thingblock-link's `/ws/ble` as far as Thing Remote sees it. No Bluetooth, no network. */
export class FakeLink implements SocketLike {
  static all: FakeLink[] = [];
  /** What the next links do. */
  static setup = {
    robots: [{ deviceId: 'r1', name: 'ThingBot-7A2C', rssi: -50 }],
    open: true,
    connect: true,
    live: true,
    ackWrites: true,
    failWrites: false,
    scanError: '',
  };
  static reset(): void {
    FakeLink.all = [];
    FakeLink.setup = {
      robots: [{ deviceId: 'r1', name: 'ThingBot-7A2C', rssi: -50 }],
      open: true,
      connect: true,
      live: true,
      ackWrites: true,
      failWrites: false,
      scanError: '',
    };
  }
  static get last(): FakeLink {
    return FakeLink.all[FakeLink.all.length - 1];
  }

  readyState = 0;
  sent: Sent[] = [];
  closed = false;
  onopen: SocketLike['onopen'] = null;
  onclose: SocketLike['onclose'] = null;
  onerror: SocketLike['onerror'] = null;
  onmessage: SocketLike['onmessage'] = null;

  constructor(readonly url = '') {
    FakeLink.all.push(this);
    queueMicrotask(() => {
      if (FakeLink.setup.open) {
        this.readyState = 1;
        this.onopen?.({});
      } else this.onerror?.({});
    });
  }

  emit(id: string, type: string, payload: object = {}): void {
    this.onmessage?.({ data: JSON.stringify({ id, type, payload }) });
  }

  private later(id: string, type: string, payload: object = {}): void {
    queueMicrotask(() => !this.closed && this.emit(id, type, payload));
  }

  send(data: string): void {
    const m = JSON.parse(data) as Sent;
    this.sent.push(m);
    const s = FakeLink.setup;
    if (m.type === 'scan') {
      if (s.scanError) return this.later(m.id, 'error', { code: 'failed', message: s.scanError });
      for (const robot of s.robots) this.later(m.id, 'device', robot);
    } else if (m.type === 'connect') {
      if (s.connect) this.later(m.id, 'result', { deviceId: m.payload.deviceId });
      else this.later(m.id, 'error', { message: 'no' });
    } else if (m.type === 'write') {
      if (s.failWrites) return this.later(m.id, 'error', { message: 'device r1 is not connected' });
      if (s.ackWrites) this.later(m.id, 'result');
      // "Are you there" is answered by a board in Live mode.
      if (s.live && m.payload.data === toBase64([1, 6]))
        this.later('', 'notify', { deviceId: m.payload.deviceId, characteristic: TX_UUID, data: toBase64([2, 6, 0]) });
    } else if (m.type !== 'cancel') this.later(m.id, 'result');
  }

  close(): void {
    this.closed = true;
    this.readyState = 3;
    queueMicrotask(() => this.onclose?.({}));
  }

  /** The motor writes so far as `[motor, speed]`, from message `from` on. */
  motors(from = 0): Array<[number, number]> {
    return this.sent
      .slice(from)
      .filter((m) => m.type === 'write')
      .map((m) => Array.from(atob(m.payload.data), (c) => c.charCodeAt(0)))
      .filter((b) => b[1] === 101)
      .map((b) => [b[2], b[3] > 127 ? b[3] - 256 : b[3]]);
  }

  /** The speed each motor was last told. */
  state(): Record<number, number> {
    return Object.fromEntries(this.motors());
  }

  /** How many times all four motors were told 0, from message `from` on. */
  stops(from = 0): number {
    const zeros = this.motors(from).filter(([, v]) => v === 0);
    return Math.min(...[1, 2, 3, 4].map((m) => zeros.filter(([id]) => id === m).length));
  }
}

export const packet = (motor: MotorId, speed: number) => toBase64(motorPacket(motor, speed));

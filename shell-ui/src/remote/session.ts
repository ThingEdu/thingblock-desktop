// One visit to the Thing Remote screen: find a robot, connect, drive, let go.
//
// Every way of stopping goes through `halt()`: it forgets what is held (so nothing resumes without
// a fresh press) and stops all four motors.

import { loadWheels, mix, saveWheels, SPEED_DEFAULT, SPEED_MAX, SPEED_MIN, vector, type Dir, type Wheels } from './drive';
import { Link, type LinkMessage, type SocketFactory, type SocketLike } from './link';
import { DEADMAN_MS, DriveLoop } from './loop';
import {
  areYouThere,
  Deframer,
  fromBase64,
  motorPacket,
  MOTORS,
  REPORT_I_AM_HERE,
  RX_UUID,
  SERVICE_UUID,
  toBase64,
  TX_UUID,
  type MotorId,
} from './protocol';

export const SCAN_MS = 15_000;
export const CONNECT_MS = 10_000;
export const HANDSHAKE_MS = 5_000;
const HANDSHAKE_AGAIN_MS = 1_500;
/** How long a stop waits to be acknowledged before going on anyway. */
export const FLUSH_MS = 800;
/** Rounds of the four stops sent at once when something is about to take the control away. */
const FLUSH_ROUNDS = 3;
const NEAR_RSSI = -65;

export type Phase = 'idle' | 'scanning' | 'list' | 'linking' | 'ready' | 'lost' | 'none' | 'btoff' | 'denied' | 'nofw' | 'nolink';

export interface Robot {
  id: string;
  name: string;
  near: boolean;
}

export interface Snapshot {
  phase: Phase;
  robots: readonly Robot[];
  /** The one being connected, driven or lost. */
  robot: Robot | null;
  held: ReadonlySet<Dir>;
  speed: number;
  wheels: Wheels;
}

const sockets: SocketFactory = (url) => new WebSocket(url) as unknown as SocketLike;

const live = new Set<RemoteSession>();

/** Stop every robot this window drives and wait (briefly) until the link has taken the stops. */
export function stopRobots(): Promise<void> {
  return Promise.all([...live].map((s) => s.flush())).then(() => undefined);
}

const wait = (ms: number) => new Promise<void>((resolve) => setTimeout(resolve, ms));

export class RemoteSession {
  private state: Snapshot = {
    phase: 'idle',
    robots: [],
    robot: null,
    held: new Set(),
    speed: SPEED_DEFAULT,
    wheels: loadWheels(),
  };
  private readonly listeners = new Set<() => void>();
  private link: Link | null = null;
  /** Set once the link has connected the peripheral: from then on stops can be written. */
  private device: string | null = null;
  private readonly held = new Map<string, Dir>();
  private braking = false;
  /** While letting go of a robot: nothing new may drive it. */
  private leaving = false;
  /** Bumped by every new intention, so an older one that is still waiting gives up. */
  private turn = 0;
  private scanId: string | null = null;
  private scanTimer: ReturnType<typeof setTimeout> | undefined;
  /** Given while reconnecting: the robot to take as soon as the scan sees it. */
  private wanted: string | null = null;
  private onReport: ((id: number) => void) | null = null;
  private deframer = new Deframer();
  private disposed = false;
  private readonly loop = new DriveLoop(
    (motor, speed) => void this.writeMotor(motor, speed),
    () => this.forget(),
  );

  constructor(private readonly factory: SocketFactory = sockets) {
    live.add(this);
  }

  subscribe = (listener: () => void) => {
    this.listeners.add(listener);
    return () => void this.listeners.delete(listener);
  };

  snapshot = () => this.state;

  private set(patch: Partial<Snapshot>): void {
    this.state = { ...this.state, ...patch };
    this.listeners.forEach((l) => l());
  }

  /* ---- finding and connecting ---- */

  private openLink(): Link {
    if (!this.link) {
      const link: Link = new Link(
        this.factory,
        (m) => this.link === link && this.event(m),
        () => this.link === link && this.linkGone(),
      );
      this.link = link;
    }
    return this.link;
  }

  private dropLink(): void {
    clearTimeout(this.scanTimer);
    const link = this.link;
    this.link = null;
    this.device = null;
    this.scanId = null;
    this.onReport = null;
    link?.close();
  }

  async search(): Promise<void> {
    this.wanted = null;
    this.set({ robots: [], robot: null });
    await this.scan('scanning');
  }

  /** Look again for the robot that was lost, then connect to it. */
  async reconnect(): Promise<void> {
    const robot = this.state.robot;
    if (!robot) return this.search();
    this.wanted = robot.id;
    this.set({ robots: [] });
    await this.scan('linking');
  }

  private async scan(phase: 'scanning' | 'linking'): Promise<void> {
    if (this.disposed) return;
    const turn = ++this.turn;
    this.stopScan();
    this.set({ phase });
    const link = this.openLink();
    try {
      await link.opened;
    } catch {
      return; // `linkGone` has said so.
    }
    if (turn !== this.turn) return;
    const id = link.nextId();
    this.scanId = id;
    this.scanTimer = setTimeout(() => {
      this.stopScan();
      this.set({ phase: phase === 'scanning' && this.state.robots.length ? 'list' : 'none' });
    }, SCAN_MS);
    link.request('scan', { services: [SERVICE_UUID] }, { id }).catch((error: Error) => {
      // A scan replaced or cancelled ends with an error nobody waits for.
      if (turn !== this.turn || this.scanId !== id) return;
      this.stopScan();
      // The link has no code for "off" or "not allowed"; only its own words can tell.
      const text = error.message;
      this.set({ phase: /permission/i.test(text) ? 'denied' : /adapter|powered|turned off/i.test(text) ? 'btoff' : 'none' });
    });
  }

  private stopScan(): void {
    clearTimeout(this.scanTimer);
    if (this.scanId) this.link?.cancel(this.scanId);
    this.scanId = null;
  }

  async connect(robot: Robot): Promise<void> {
    if (this.disposed) return;
    const turn = ++this.turn;
    this.stopScan();
    this.wanted = null;
    this.set({ phase: 'linking', robot });
    const link = this.openLink();
    try {
      await link.opened;
      await link.request('connect', { deviceId: robot.id }, { timeoutMs: CONNECT_MS });
    } catch {
      if (turn !== this.turn) return;
      this.dropLink();
      this.set({ phase: 'none' });
      return;
    }
    if (turn !== this.turn) return;
    this.device = robot.id;
    this.deframer = new Deframer();
    try {
      await this.handshake(link, robot.id);
    } catch {
      if (turn !== this.turn) return;
      // No Live mode on it: let the peripheral go.
      this.dropLink();
      this.set({ phase: 'nofw' });
      return;
    }
    if (turn !== this.turn) return;
    this.held.clear();
    this.braking = false;
    this.leaving = false;
    this.loop.start();
    // It may still be running from before the connection was lost.
    this.loop.stop();
    this.set({ phase: 'ready', held: new Set() });
  }

  private async handshake(link: Link, deviceId: string): Promise<void> {
    await link.request(
      'subscribe',
      { deviceId, service: SERVICE_UUID, characteristic: TX_UUID },
      { timeoutMs: HANDSHAKE_MS },
    );
    let again: ReturnType<typeof setInterval> | undefined;
    let limit: ReturnType<typeof setTimeout> | undefined;
    try {
      await new Promise<void>((resolve, reject) => {
        const ask = () => this.writeBytes(areYouThere()).catch(reject);
        this.onReport = (id) => id === REPORT_I_AM_HERE && resolve();
        limit = setTimeout(() => reject(new Error('no answer')), HANDSHAKE_MS);
        again = setInterval(ask, HANDSHAKE_AGAIN_MS);
        ask();
      });
    } finally {
      clearTimeout(limit);
      clearInterval(again);
      this.onReport = null;
    }
  }

  /** Give up whatever is being looked for or connected. */
  cancel(): void {
    this.turn++;
    this.stopScan();
    this.dropLink();
    this.wanted = null;
    this.set({ phase: 'idle', robot: null, robots: [] });
  }

  private event(message: LinkMessage): void {
    const p = message.payload ?? {};
    if (message.type === 'device' && message.id === this.scanId) {
      const robot: Robot = {
        id: String(p.deviceId),
        name: typeof p.name === 'string' && p.name ? p.name : 'ThingBot',
        near: typeof p.rssi === 'number' && p.rssi >= NEAR_RSSI,
      };
      if (this.wanted) {
        if (robot.id === this.wanted) void this.connect(robot);
        return;
      }
      const at = this.state.robots.findIndex((r) => r.id === robot.id);
      const robots = [...this.state.robots];
      if (at < 0) robots.push(robot);
      else robots[at] = robot;
      this.set({ robots });
    } else if (message.type === 'notify' && p.deviceId === this.device) {
      if (String(p.characteristic).toLowerCase() !== TX_UUID) return;
      for (const report of this.deframer.push(fromBase64(String(p.data)))) this.onReport?.(report.id);
    } else if (message.type === 'disconnected' && p.deviceId === this.device) {
      this.lost();
    }
  }

  private linkGone(): void {
    const phase = this.state.phase;
    this.turn++;
    this.loop.end();
    this.forget();
    this.dropLink();
    this.set({ phase: phase === 'ready' || phase === 'lost' ? 'lost' : 'nolink' });
  }

  private lost(): void {
    this.turn++;
    this.loop.end();
    this.forget();
    this.dropLink();
    this.set({ phase: 'lost' });
  }

  /* ---- driving ---- */

  private writeBytes(bytes: number[]): Promise<unknown> {
    if (!this.link || !this.device) return Promise.resolve();
    return this.link.request('write', {
      deviceId: this.device,
      service: SERVICE_UUID,
      characteristic: RX_UUID,
      data: toBase64(bytes),
      withResponse: false,
    });
  }

  private writeMotor(motor: MotorId, speed: number): Promise<unknown> {
    const link = this.link;
    return this.writeBytes(motorPacket(motor, speed)).catch(() => {
      // A refused write means the robot is no longer ours. Closing our own link fails the pending
      // writes too; `link !== this.link` keeps that from counting.
      if (link === this.link && this.state.phase === 'ready' && !this.disposed) this.lost();
    });
  }

  private apply(): void {
    const dirs = new Set(this.held.values());
    this.loop.move(mix(vector(dirs), this.state.wheels, this.state.speed));
    this.set({ held: dirs });
  }

  /** `source` is one key or one pointer, so letting one go leaves the others. */
  press(source: string, dir: Dir): void {
    if (this.state.phase !== 'ready' || this.braking || this.leaving) return;
    this.held.set(source, dir);
    this.apply();
  }

  release(source: string): void {
    if (this.held.delete(source)) this.apply();
  }

  private forget(): void {
    this.held.clear();
    this.braking = false;
    if (this.state.held.size) this.set({ held: new Set() });
  }

  /** Stop, and forget everything held. */
  halt(): void {
    this.forget();
    this.loop.stop();
  }

  /** The stop key: nothing else drives while it is down. */
  brake(on: boolean): void {
    if (on) this.halt();
    this.braking = on;
  }

  /** The screen is alive and still holds what it holds. */
  beat(): void {
    this.loop.refresh();
  }

  setSpeed(speed: number): void {
    const next = Math.max(SPEED_MIN, Math.min(SPEED_MAX, Math.round(speed) || SPEED_MIN));
    this.set({ speed: next });
    if (this.held.size) this.apply();
  }

  setWheels(wheels: Wheels): void {
    // A motor that stops being a wheel must not be left turning.
    this.halt();
    saveWheels(wheels);
    this.set({ wheels });
  }

  /** Halt and send the stops several times; resolves when the link has taken the last one. */
  async flush(): Promise<void> {
    this.halt();
    if (!this.device) return;
    let last: Promise<unknown> = Promise.resolve();
    for (let round = 0; round < FLUSH_ROUNDS; round++) {
      for (const motor of MOTORS) last = this.writeMotor(motor, 0);
    }
    await Promise.race([last, wait(FLUSH_MS)]);
  }

  /** Stop first, then disconnect. */
  async disconnect(): Promise<void> {
    const turn = ++this.turn;
    this.leaving = true;
    this.stopScan();
    const link = this.link;
    const device = this.device;
    if (link && device) {
      await this.flush();
      // Let the loop repeat the stop over some ticks too.
      await wait(DEADMAN_MS);
      if (turn !== this.turn) return;
      this.loop.end();
      await link.request('disconnect', { deviceId: device }, { timeoutMs: FLUSH_MS }).catch(() => undefined);
    }
    if (turn !== this.turn) return;
    this.loop.end();
    this.dropLink();
    this.set({ phase: 'idle', robot: null, robots: [] });
  }

  /** The screen is left. The first stops go out before this returns. */
  async dispose(): Promise<void> {
    if (this.disposed) return;
    this.disposed = true;
    await this.disconnect();
    live.delete(this);
  }
}

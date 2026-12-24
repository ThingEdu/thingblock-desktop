// The motor command pump. Ported from the control loop of ThingEdu's thingbot-remote (see
// THIRD-PARTY-NOTICES.md), for keys and buttons instead of a joystick.
//
// Writes are without response, so a lost packet would leave a wheel at its old speed: hence the
// keepalive and the repeated stop. And a robot still driving after the person stopped asking is the
// thing to avoid: hence the dead man's switch.

import { stopped, type Speeds } from './drive';
import { MOTORS, type MotorId } from './protocol';

export const TICK_MS = 50;
/** The whole state is sent again this often, changed or not. */
export const KEEPALIVE_MS = 500;
/** No sign from the input for this long (or a tick this late) and the robot is stopped. */
export const DEADMAN_MS = 300;
/** Ticks on which a stop is sent again. */
export const STOP_DRAIN_TICKS = 4;

export class DriveLoop {
  private target: Speeds = stopped();
  private sent: Speeds = stopped();
  private lastRefresh = 0;
  private lastTick = 0;
  private lastFull = 0;
  private drain = 0;
  private timer: ReturnType<typeof setInterval> | null = null;

  constructor(
    private readonly write: (motor: MotorId, speed: number) => void,
    /** The loop stopped the robot by itself: whatever was held no longer counts. */
    private readonly onStall: () => void,
  ) {}

  get moving(): boolean {
    return MOTORS.some((m) => this.target[m] !== 0);
  }

  start(): void {
    if (this.timer) return;
    this.lastTick = this.lastRefresh = this.lastFull = Date.now();
    this.timer = setInterval(() => this.tick(), TICK_MS);
  }

  end(): void {
    if (this.timer) clearInterval(this.timer);
    this.timer = null;
    this.target = stopped();
    this.sent = stopped();
    this.drain = 0;
  }

  /** A new wish from the input: what changed goes out now, not on the next tick. */
  move(speeds: Speeds): void {
    if (!this.timer) return;
    this.lastRefresh = Date.now();
    this.target = speeds;
    if (!this.moving) return this.stop();
    this.drain = 0;
    this.send(MOTORS.filter((m) => this.sent[m] !== speeds[m]));
  }

  /** The input is alive and still wants the same. */
  refresh(): void {
    this.lastRefresh = Date.now();
  }

  /** All four motors, now, and again on the next ticks. */
  stop(): void {
    if (!this.timer) return;
    this.target = stopped();
    this.drain = STOP_DRAIN_TICKS;
    this.send(MOTORS);
  }

  private send(motors: readonly MotorId[]): void {
    for (const m of motors) {
      this.sent[m] = this.target[m];
      this.write(m, this.target[m]);
    }
  }

  private tick(): void {
    const now = Date.now();
    const late = now - this.lastTick > DEADMAN_MS;
    this.lastTick = now;
    if (this.moving && (late || now - this.lastRefresh > DEADMAN_MS)) {
      this.stop();
      this.onStall();
      return;
    }
    if (this.drain > 0) {
      this.drain -= 1;
      this.send(MOTORS);
    } else if (now - this.lastFull >= KEEPALIVE_MS) {
      this.lastFull = now;
      this.send(MOTORS);
    }
  }
}

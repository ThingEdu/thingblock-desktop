// The `/ws/ble` envelope of thingblock-link: `{id, type, payload}` both ways.

export const LINK_URL = 'ws://127.0.0.1:3030/ws/ble';

export interface SocketLike {
  readyState: number;
  send(data: string): void;
  close(): void;
  onopen: ((event: unknown) => void) | null;
  onclose: ((event: unknown) => void) | null;
  onerror: ((event: unknown) => void) | null;
  onmessage: ((event: { data: unknown }) => void) | null;
}

export type SocketFactory = (url: string) => SocketLike;

export interface LinkMessage {
  id: string;
  type: string;
  payload: Record<string, unknown>;
}

const OPEN = 1;

interface Pending {
  done: (payload: Record<string, unknown>) => void;
  fail: (error: Error) => void;
}

export class Link {
  private readonly socket: SocketLike;
  private readonly pending = new Map<string, Pending>();
  private count = 0;
  private closed = false;
  readonly opened: Promise<void>;

  constructor(
    factory: SocketFactory,
    /** Everything that is not the answer to a request: scan hits, notifications, disconnects. */
    private readonly onEvent: (message: LinkMessage) => void,
    /** The socket went away without being asked to. */
    onGone: () => void,
  ) {
    this.socket = factory(LINK_URL);
    let fail: (e: Error) => void = () => undefined;
    this.opened = new Promise<void>((resolve, reject) => {
      this.socket.onopen = () => resolve();
      fail = reject;
    });
    this.opened.catch(() => undefined);
    const gone = () => {
      if (this.closed) return;
      this.closed = true;
      fail(new Error('link closed'));
      this.failAll('link closed');
      onGone();
    };
    this.socket.onclose = gone;
    this.socket.onerror = gone;
    this.socket.onmessage = (event) => this.receive(event.data);
  }

  private receive(data: unknown): void {
    let message: LinkMessage;
    try {
      message = JSON.parse(String(data)) as LinkMessage;
    } catch {
      return;
    }
    const waiting = this.pending.get(message.id);
    if (waiting && (message.type === 'result' || message.type === 'error')) {
      this.pending.delete(message.id);
      if (message.type === 'result') waiting.done(message.payload ?? {});
      else waiting.fail(new Error(String(message.payload?.message ?? 'failed')));
      return;
    }
    this.onEvent(message);
  }

  nextId(): string {
    return `remote-${++this.count}`;
  }

  /** Written to the socket before this returns, so a stop is never queued behind a timer. */
  request(
    type: string,
    payload: Record<string, unknown>,
    { id = this.nextId(), timeoutMs }: { id?: string; timeoutMs?: number } = {},
  ): Promise<Record<string, unknown>> {
    return new Promise((done, fail) => {
      if (this.closed || this.socket.readyState !== OPEN) return fail(new Error('link closed'));
      let timer: ReturnType<typeof setTimeout> | undefined;
      this.pending.set(id, {
        done: (p) => (clearTimeout(timer), done(p)),
        fail: (e) => (clearTimeout(timer), fail(e)),
      });
      if (timeoutMs)
        timer = setTimeout(() => {
          this.pending.delete(id);
          fail(new Error('timeout'));
        }, timeoutMs);
      this.socket.send(JSON.stringify({ id, type, payload }));
    });
  }

  /** `cancel` has no answer of its own: the scan it names answers. */
  cancel(id: string): void {
    if (this.closed || this.socket.readyState !== OPEN) return;
    this.socket.send(JSON.stringify({ id, type: 'cancel', payload: {} }));
  }

  private failAll(reason: string): void {
    const waiting = [...this.pending.values()];
    this.pending.clear();
    waiting.forEach((p) => p.fail(new Error(reason)));
  }

  close(): void {
    if (this.closed) return;
    this.closed = true;
    this.failAll('closed');
    this.socket.close();
  }
}

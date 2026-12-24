import { useCallback, useEffect, useRef, useState } from 'react';

import { identity, onDevicesChanged, type DeviceRow, type DevicesState, type Power } from './account/identity';

/** How often the list is read again while the Devices screen is open. */
export const POLL_MS = 5000;
/** Background reads that may fail in a row before the list is given up. */
export const MISSES = 3;
/** After a command: how often the list is read until it shows what was asked, and for how long. */
export const CONFIRM_EVERY_MS = 1000;
export const CONFIRM_FOR_MS = 5000;
const wait = (ms: number) => new Promise<void>((resolve) => setTimeout(resolve, ms));

export type Listing =
  | { kind: 'loading' }
  | { kind: 'rows'; rows: DeviceRow[]; location: string | null }
  | { kind: 'error' };

/** A switch the person pressed: under way, or not carried out. `on` is what was asked. */
export interface Send {
  status: 'sending' | 'failed';
  on: boolean;
}

/** One channel of one device, or the whole device (`element` null). */
export const sendKey = (id: string, element: number | null) => JSON.stringify([id, element]);

function stateOf(rows: DeviceRow[], key: string): Power | undefined {
  const [id, element] = JSON.parse(key) as [string, number | null];
  const device = rows.find((d) => d.id === id);
  return element === null ? device?.power : device?.channels?.find((c) => c.element === element)?.power;
}

/**
 * The class devices, for the Devices screen, the sidebar and the home strip. `enabled`: this person
 * has devices and the list is wanted. `watching`: the Devices screen is on, so it is read every
 * `POLL_MS`. Nothing read for one session is kept once the service says it is no longer ready.
 */
export function useClassDevices(enabled: boolean, watching: boolean) {
  const [state, setState] = useState<DevicesState | null>(null);
  const [listing, setListing] = useState<Listing>({ kind: 'loading' });
  const [sends, setSends] = useState<Record<string, Send>>({});
  // Grows with every "Làm mới" / "Thử lại": the state and the list are read again.
  const [round, setRound] = useState(0);

  useEffect(() => {
    if (!enabled) return;
    let alive = true;
    let stop: (() => void) | undefined;
    onDevicesChanged((next) => alive && setState(next))
      .then((unlisten) => (alive ? (stop = unlisten) : unlisten()))
      .catch(() => undefined);
    return () => {
      alive = false;
      stop?.();
    };
  }, [enabled]);
  useEffect(() => {
    if (!enabled) return;
    let alive = true;
    identity
      .devicesState()
      .then((current) => alive && current && setState(current))
      .catch(() => undefined);
    return () => {
      alive = false;
    };
  }, [enabled, watching, round]);

  const ready = enabled && state?.state === 'ready' && state.signedIn && !state.signingIn;

  // Reads can overlap (the timer, a command, "Làm mới"): only one newer than what is shown is
  // applied. `session` changes whenever what was read so far stops being this person's.
  const order = useRef({ sent: 0, shown: 0, session: 0, misses: 0 });

  // Answers the devices it put on screen; `undefined` when this read changed nothing. A `quiet`
  // read (waiting for a command to show) does not count towards giving the list up.
  const read = useCallback(async (quiet = false): Promise<DeviceRow[] | undefined> => {
    const o = order.current;
    const seq = ++o.sent;
    const session = o.session;
    const stale = () => session !== o.session || seq < o.shown;
    try {
      const list = await identity.devicesList();
      if (stale()) return;
      o.shown = seq;
      o.misses = 0;
      setListing({ kind: 'rows', rows: list.devices, location: list.location ?? null });
      // A "no answer" that turns out to have been carried out says nothing any more.
      setSends((all) => {
        const kept = Object.entries(all).filter(
          ([key, send]) => !(send.status === 'failed' && stateOf(list.devices, key) === (send.on ? 'on' : 'off')),
        );
        return kept.length === Object.keys(all).length ? all : Object.fromEntries(kept);
      });
      return list.devices;
    } catch (error) {
      if (stale() || (quiet && String(error) === 'unavailable')) return;
      o.shown = seq;
      const code = String(error);
      o.misses += 1;
      // An account without a location (home) has nothing to list: the empty state, not an error.
      if (code === 'no_location') setListing({ kind: 'rows', rows: [], location: null });
      else if (code === 'not_ready') setListing({ kind: 'loading' });
      else
        setListing((shown) =>
          // One missed read keeps what is on screen; somebody else's account never does.
          shown.kind === 'rows' && code === 'unavailable' && o.misses < MISSES ? shown : { kind: 'error' },
        );
    }
  }, []);

  useEffect(() => {
    if (ready) return;
    order.current.session += 1;
    order.current.misses = 0;
    setListing({ kind: 'loading' });
    setSends({});
  }, [ready]);

  useEffect(() => {
    if (!ready) return;
    void read();
  }, [ready, state?.thingeduState, watching, round, read]);

  // The next read is timed from the end of the last one, so a slow service is never piled up on.
  useEffect(() => {
    if (!ready || !watching) return;
    let alive = true;
    let timer: ReturnType<typeof setTimeout>;
    const next = () => {
      timer = setTimeout(() => void read().finally(() => alive && next()), POLL_MS);
    };
    next();
    return () => {
      alive = false;
      clearTimeout(timer);
    };
  }, [ready, watching, read]);

  // Gone from the screen: nothing still waiting for a command may go on reading.
  useEffect(() => () => void (order.current.session += 1), []);

  const send = useCallback(
    async (id: string, element: number | null, on: boolean) => {
      const key = sendKey(id, element);
      const session = order.current.session;
      const same = () => session === order.current.session;
      setSends((all) => ({ ...all, [key]: { status: 'sending', on } }));
      const done = () =>
        setSends(({ [key]: _, ...rest }) => rest);
      try {
        await identity.devicesControl(id, element, on);
        if (!same()) return;
        // Accepted only means "handed over": the state can arrive later. The switch stays where
        // it was put until the list agrees, or for so long; the command is not sent again.
        const until = Date.now() + CONFIRM_FOR_MS;
        for (;;) {
          const rows = await Promise.race([read(true), wait(until - Date.now()).then(() => undefined)]);
          if (!same()) return;
          if (rows && stateOf(rows, key) === (on ? 'on' : 'off')) break;
          if (Date.now() >= until) break;
          await wait(Math.min(CONFIRM_EVERY_MS, until - Date.now()));
          if (!same()) return;
        }
        done();
      } catch {
        if (!same()) return;
        setSends((all) => ({ ...all, [key]: { status: 'failed', on } }));
        void read();
      }
    },
    [read],
  );

  const refresh = useCallback(() => {
    order.current.misses = 0;
    setListing((shown) => (shown.kind === 'error' ? { kind: 'loading' } : shown));
    setRound((n) => n + 1);
  }, []);

  const down = state !== null && state.state !== 'ready' && state.state !== 'starting';
  const shown: Listing = down ? { kind: 'error' } : ready ? listing : { kind: 'loading' };
  return { state, listing: shown, sends, send, refresh };
}

export type ClassDevices = ReturnType<typeof useClassDevices>;

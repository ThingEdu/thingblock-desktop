import { useCallback, useEffect, useRef, useState } from 'react';

import {
  identity,
  onDevicesChanged,
  type DeviceRow,
  type DevicesList,
  type DevicesState,
  type LocationRow,
  type Power,
} from './account/identity';

/** How often the list is read again while the Devices screen or the home strip is on screen. */
export const POLL_MS = 5000;
/** Background reads that may fail in a row before the list is given up. */
export const MISSES = 3;
/** After a command: how often the list is read until it shows what was asked, and for how long. */
export const CONFIRM_EVERY_MS = 1000;
export const CONFIRM_FOR_MS = 5000;
const wait = (ms: number) => new Promise<void>((resolve) => setTimeout(resolve, ms));

export type Listing =
  | { kind: 'loading' }
  | { kind: 'rows'; rows: DeviceRow[] }
  | { kind: 'error' };

/** Which location is being looked at, and what else the account has. */
export interface Places {
  location: string | null;
  locationId: string | null;
  locations: LocationRow[];
  /** Another location was chosen and the service has not answered yet. */
  switching: boolean;
}

export const NOWHERE: Places = { location: null, locationId: null, locations: [], switching: false };

const placesOf = (list: DevicesList): Places => ({
  location: list.location ?? null,
  locationId: list.locationId ?? null,
  locations: list.locations ?? [],
  switching: false,
});

/** A switch the person pressed: under way, or not carried out. `on` is what was asked. */
export interface Send {
  status: 'sending' | 'failed';
  on: boolean;
  /** What the switch showed when it was pressed; it goes back to that if nothing confirms. */
  before?: Power;
  /** Failed only: reads numbered above this one began after the command was given up. */
  since?: number;
  /** A read since then showed something else than what was asked. */
  differed?: boolean;
}

/** A brightness let go of: under way, or not carried out. */
export interface Level {
  status: 'sending' | 'failed';
  value: number;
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
 * has devices and the list is wanted. `watching`: the list is on screen (Devices screen or home
 * strip), so it is read every `POLL_MS`. Nothing read for one session is kept once the service says it is no longer ready.
 */
export function useClassDevices(enabled: boolean, watching: boolean) {
  const [state, setState] = useState<DevicesState | null>(null);
  const [listing, setListing] = useState<Listing>({ kind: 'loading' });
  const [sends, setSends] = useState<Record<string, Send>>({});
  const [levels, setLevels] = useState<Record<string, Level>>({});
  // The service went to another location by itself (e.g. the last device of this one is gone).
  const [moved, setMoved] = useState<string | null>(null);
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
  const order = useRef({ sent: 0, shown: 0, session: 0, misses: 0, switching: false });
  const [places, setPlaces] = useState<Places>(NOWHERE);
  const placesNow = useRef(places);
  placesNow.current = places;

  const rowsNow = useRef<DeviceRow[]>([]);
  const sendsNow = useRef(sends);
  sendsNow.current = sends;

  // Answers the devices it put on screen; `undefined` when this read changed nothing. A `quiet`
  // read (waiting for a command to show) does not count towards giving the list up.
  const read = useCallback(async (quiet = false): Promise<DeviceRow[] | undefined> => {
    const o = order.current;
    // What is read while the location changes may be of either one.
    if (o.switching) return;
    const seq = ++o.sent;
    const session = o.session;
    const stale = () => session !== o.session || seq < o.shown;
    try {
      const list = await identity.devicesList();
      if (stale()) return;
      o.shown = seq;
      o.misses = 0;
      rowsNow.current = list.devices;
      setListing({ kind: 'rows', rows: list.devices });
      const was = placesNow.current.locationId;
      if (was && list.locationId && was !== list.locationId) setMoved(list.location ?? list.locationId);
      placesNow.current = placesOf(list);
      setPlaces(placesNow.current);
      // A list that merely agrees with what was asked proves nothing about a command that was not
      // confirmed. Only a change to it, seen after the command was given up, is a confirmation
      // that came late (or a report from the device).
      setSends((all) => {
        let changed = false;
        const kept: Record<string, Send> = {};
        for (const [key, send] of Object.entries(all)) {
          const now = stateOf(list.devices, key);
          if (send.status !== 'failed' || now === undefined || seq <= (send.since ?? 0)) kept[key] = send;
          else if (now !== (send.on ? 'on' : 'off')) {
            kept[key] = send.differed ? send : { ...send, differed: true };
            changed ||= !send.differed;
          } else if (send.differed) changed = true;
          else kept[key] = send;
        }
        return changed ? kept : all;
      });
      return list.devices;
    } catch (error) {
      if (stale() || (quiet && String(error) === 'unavailable')) return;
      o.shown = seq;
      const code = String(error);
      o.misses += 1;
      // No location (home) is open: nothing to list, and the screen says which of the two it is.
      if (code === 'no_location') {
        setListing({ kind: 'rows', rows: [] });
        setPlaces(NOWHERE);
      }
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
    order.current.switching = false;
    setListing({ kind: 'loading' });
    setPlaces(NOWHERE);
    setSends({});
    setLevels({});
    setMoved(null);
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
      // After a command nothing confirmed, the list may hold the asked value: not that one.
      const earlier = sendsNow.current[key];
      const before = earlier?.status === 'failed' ? earlier.before : stateOf(rowsNow.current, key);
      setSends((all) => ({ ...all, [key]: { status: 'sending', on, before } }));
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
        setSends((all) => ({ ...all, [key]: { status: 'failed', on, before, since: order.current.sent } }));
        void read();
      }
    },
    [read],
  );

  const brightness = useCallback(
    async (id: string, value: number) => {
      const session = order.current.session;
      const same = () => session === order.current.session;
      setLevels((all) => ({ ...all, [id]: { status: 'sending', value } }));
      try {
        await identity.devicesSetBrightness(id, value);
        if (!same()) return;
        await read(true);
        if (same()) setLevels(({ [id]: _, ...rest }) => rest);
      } catch {
        if (!same()) return;
        setLevels((all) => ({ ...all, [id]: { status: 'failed', value } }));
        void read();
      }
    },
    [read],
  );

  /** After something was changed: read at once. */
  const reload = useCallback(async () => void (await read()), [read]);
  const clearMoved = useCallback(() => setMoved(null), []);

  const refresh = useCallback(() => {
    order.current.misses = 0;
    setListing((shown) => (shown.kind === 'error' ? { kind: 'loading' } : shown));
    setRound((n) => n + 1);
  }, []);

  /** Look at another location. Rejects when the service did not switch. */
  const choose = useCallback(
    async (to: LocationRow) => {
      const o = order.current;
      const before = placesNow.current;
      if (o.switching || to.id === before.locationId) return;
      // Reads and commands under way belong to the location being left.
      const session = ++o.session;
      o.switching = true;
      setSends({});
      setLevels({});
      setListing({ kind: 'loading' });
      // Kept at hand too: the next read compares with it, and it was chosen, not moved to.
      placesNow.current = { ...before, location: to.name, locationId: to.id, switching: true };
      setPlaces(placesNow.current);
      try {
        await identity.devicesSetLocation(to.id);
      } catch (error) {
        if (session === o.session) setPlaces((placesNow.current = before));
        throw error;
      } finally {
        if (session === o.session) {
          o.switching = false;
          void read();
        }
      }
    },
    [read],
  );

  const down = state !== null && state.state !== 'ready' && state.state !== 'starting';
  const shown: Listing = down ? { kind: 'error' } : ready ? listing : { kind: 'loading' };
  return {
    state,
    listing: shown,
    places: ready ? places : NOWHERE,
    sends,
    send,
    levels,
    brightness,
    moved,
    clearMoved,
    reload,
    refresh,
    choose,
  };
}

export type ClassDevices = ReturnType<typeof useClassDevices>;

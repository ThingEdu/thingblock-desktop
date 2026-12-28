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
/** On the Devices screen: a press on the switch itself has to show at once. */
export const DEVICES_POLL_MS = 1500;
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
  /** The account has no location at all, as opposed to none being open. */
  none?: boolean;
}

export const NOWHERE: Places = { location: null, locationId: null, locations: [], switching: false };

const placesOf = (list: DevicesList): Places => ({
  location: list.location ?? null,
  locationId: list.locationId ?? null,
  locations: list.locations ?? [],
  switching: false,
  none: list.noLocations === true,
});

/** How long a press shows as on its way; after that it is "not confirmed" and nothing else changes. */
export const WAIT_MARK_MS = 3000;
/** Before a command refused as one too many is sent once more. */
export const BUSY_AGAIN_MS = 1000;

/**
 * A switch the person pressed. Nothing is ever locked by it: the next press replaces it. `on` is
 * what was asked.
 * - `sending`, then after `WAIT_MARK_MS` `unconfirmed`: the switch stands where it was put.
 * - `unconfirmed` with `gaveUp`: the service heard nothing; the next read says where it stands.
 * - `failed`: the command could not be given at all (service, connection, refusal).
 */
export interface Send {
  status: 'sending' | 'unconfirmed' | 'failed';
  on: boolean;
  /** What the switch showed before the first press that is not yet confirmed. */
  before?: Power;
  /** Reads numbered above this one began after the press (failed: after the failure). */
  since: number;
  /** A read since then showed something else than what was asked. */
  differed?: boolean;
  /** Reads numbered above this one began after the service gave up. */
  gaveUp?: number;
  /** Such a read has arrived: the switch follows the list again. */
  told?: boolean;
}

/** Sent, but the device has not said it did it: no answer, or only taken by the controller. */
const unanswered = (error: unknown) => ['no_answer', 'unconfirmed'].includes(String(error));

/** What a switch shows: what the list says, or what a press that is still open asked. */
export function shownPower(power: Power, confirmed: boolean | null | undefined, send?: Send): Power {
  if (!send) return power;
  if (send.status === 'failed') return send.before ?? power;
  const asked = send.on ? 'on' : 'off';
  if (!send.told) return asked;
  // A list that only repeats what was asked, with nothing saying the device said so, proves nothing.
  // `false` is the service's own word "taken as done, not confirmed": its value is shown.
  return power === asked && confirmed == null && !send.differed ? (send.before ?? power) : power;
}

/** A brightness let go of: under way, not confirmed, or not given at all. */
export interface Level {
  status: 'sending' | 'unconfirmed' | 'failed';
  value: number;
}

/** One channel of one device, or the whole device (`element` null). */
export const sendKey = (id: string, element: number | null) => JSON.stringify([id, element]);

function stateOf(rows: DeviceRow[], key: string): Power | undefined {
  const [id, element] = JSON.parse(key) as [string, number | null];
  const device = rows.find((d) => d.id === id);
  return element === null ? device?.power : device?.channels?.find((c) => c.element === element)?.power;
}

function confirmedOf(rows: DeviceRow[], key: string): boolean | null | undefined {
  const [id, element] = JSON.parse(key) as [string, number | null];
  const channels = rows.find((d) => d.id === id)?.channels ?? [];
  return (element === null ? channels[0] : channels.find((c) => c.element === element))?.confirmed;
}

/** What one read says about the presses that are still open. */
function afterRead(all: Record<string, Send>, rows: DeviceRow[], seq: number): Record<string, Send> {
  let changed = false;
  const kept: Record<string, Send> = {};
  for (const [key, send] of Object.entries(all)) {
    const now = stateOf(rows, key);
    // A read that began before the press knows nothing of it.
    if (now === undefined || seq <= send.since) {
      kept[key] = send;
      continue;
    }
    const agrees = now === (send.on ? 'on' : 'off');
    const confirmed = confirmedOf(rows, key);
    // The device said so: the list says it did, or the value changed to it under our eyes.
    const said =
      agrees && confirmed !== false && (send.differed || (confirmed === true && send.before !== now));
    if (said) {
      changed = true;
      continue;
    }
    const differed = send.differed || !agrees;
    const told = send.told || (send.gaveUp !== undefined && seq > send.gaveUp);
    changed ||= differed !== !!send.differed || told !== !!send.told;
    kept[key] = differed !== !!send.differed || told !== !!send.told ? { ...send, differed, told } : send;
  }
  return changed ? kept : all;
}

/**
 * The class devices, for the Devices screen, the sidebar and the home strip. `enabled`: this person
 * has devices and the list is wanted. `watching`: the list is on screen (Devices screen or home
 * strip), so it is read every `POLL_MS`. Nothing read for one session is kept once the service says it is no longer ready.
 */
export function useClassDevices(enabled: boolean, watching: boolean, onScreen = false) {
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
  const order = useRef({ sent: 0, shown: 0, session: 0, misses: 0, missedSince: 0, switching: false });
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
      setSends((all) => afterRead(all, list.devices, seq));
      return list.devices;
    } catch (error) {
      if (stale() || (quiet && String(error) === 'unavailable')) return;
      o.shown = seq;
      const code = String(error);
      if (o.misses === 0) o.missedSince = Date.now();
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
          // A few misses over too short a time (the Devices screen reads often) are not giving up.
          shown.kind === 'rows' &&
          code === 'unavailable' &&
          (o.misses < MISSES || Date.now() - o.missedSince < (MISSES - 1) * POLL_MS)
            ? shown
            : { kind: 'error' },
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
      timer = setTimeout(() => void read().finally(() => alive && next()), onScreen ? DEVICES_POLL_MS : POLL_MS);
    };
    next();
    return () => {
      alive = false;
      clearTimeout(timer);
    };
  }, [ready, watching, onScreen, read]);

  // Entering the Devices screen: the devices are asked, not only what is remembered of them.
  useEffect(() => {
    if (ready && onScreen) identity.devicesRefresh().catch(() => undefined);
  }, [ready, onScreen]);

  // Gone from the screen: nothing still waiting for a command may go on reading.
  useEffect(() => () => void (order.current.session += 1), []);

  // The number of the latest press of each switch: an older command's answer is nobody's.
  const presses = useRef<Record<string, number>>({});

  const send = useCallback(
    async (id: string, element: number | null, on: boolean) => {
      const key = sendKey(id, element);
      const session = order.current.session;
      const press = (presses.current[key] ?? 0) + 1;
      presses.current[key] = press;
      const latest = () => session === order.current.session && presses.current[key] === press;
      const earlier = sendsNow.current[key];
      // Where it stood before anything unconfirmed was asked of it.
      const before = earlier && !earlier.told ? earlier.before : stateOf(rowsNow.current, key);
      const change = (to: (now: Send) => Send) =>
        setSends((all) => (latest() && all[key] ? { ...all, [key]: to(all[key]) } : all));
      const done = () => latest() && setSends(({ [key]: _, ...rest }) => rest);
      const entry: Send = { status: 'sending', on, before, since: order.current.sent };
      sendsNow.current = { ...sendsNow.current, [key]: entry };
      setSends((all) => ({ ...all, [key]: entry }));
      const mark = setTimeout(
        () => change((now) => (now.status === 'sending' ? { ...now, status: 'unconfirmed' } : now)),
        WAIT_MARK_MS,
      );
      try {
        try {
          await identity.devicesControl(id, element, on);
        } catch (error) {
          if (String(error) !== 'busy' || !latest()) throw error;
          await wait(BUSY_AGAIN_MS);
          if (!latest()) return;
          await identity.devicesControl(id, element, on);
        }
        if (!latest()) return;
        // Accepted: the state can arrive a little later. The switch stays where it was put until
        // the list agrees, or for so long; the command is not sent again.
        const until = Date.now() + CONFIRM_FOR_MS;
        for (;;) {
          const rows = await Promise.race([read(true), wait(until - Date.now()).then(() => undefined)]);
          if (!latest()) return;
          if (rows && stateOf(rows, key) === (on ? 'on' : 'off')) break;
          if (Date.now() >= until) break;
          await wait(Math.min(CONFIRM_EVERY_MS, until - Date.now()));
          if (!latest()) return;
        }
        done();
      } catch (error) {
        if (!latest()) return;
        // A newer command (of the programming window, say) took its place: nothing to say.
        if (String(error) === 'replaced') {
          done();
          void read();
          return;
        }
        const sent = order.current.sent;
        change((now) =>
          unanswered(error)
            ? { ...now, status: 'unconfirmed', gaveUp: sent }
            : { ...now, status: 'failed', since: sent },
        );
        void read();
      } finally {
        clearTimeout(mark);
      }
    },
    [read],
  );

  const brightness = useCallback(
    async (id: string, value: number) => {
      const key = `${id}#brightness`;
      const session = order.current.session;
      const press = (presses.current[key] ?? 0) + 1;
      presses.current[key] = press;
      // As with a switch: the latest one wins, an older answer is nobody's.
      const latest = () => session === order.current.session && presses.current[key] === press;
      setLevels((all) => ({ ...all, [id]: { status: 'sending', value } }));
      try {
        await identity.devicesSetBrightness(id, value);
        if (!latest()) return;
        await read(true);
        if (latest()) setLevels(({ [id]: _, ...rest }) => rest);
      } catch (error) {
        if (!latest()) return;
        if (String(error) === 'replaced') {
          setLevels(({ [id]: _, ...rest }) => rest);
          void read();
          return;
        }
        const status = unanswered(error) ? 'unconfirmed' : 'failed';
        setLevels((all) => ({ ...all, [id]: { status, value } }));
        void read();
      }
    },
    [read],
  );

  /** After something was changed: read at once. */
  const reload = useCallback(() => read(), [read]);
  const clearMoved = useCallback(() => setMoved(null), []);

  const refresh = useCallback(() => {
    order.current.misses = 0;
    setListing((shown) => (shown.kind === 'error' ? { kind: 'loading' } : shown));
    // The devices are asked first; the list is read whether or not that could be done.
    identity
      .devicesRefresh()
      .catch(() => undefined)
      .finally(() => setRound((n) => n + 1));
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

import { useEffect, useState } from 'react';

import { identity, onDevicesChanged, type DevicesState } from './account/identity';

/**
 * How many class devices there are and how many are on, for the home strip. `null` until the list
 * has really been read: a number that is not known is not shown.
 */
export function useDeviceCount(enabled: boolean): { n: number; on: number } | null {
  const [state, setState] = useState<DevicesState | null>(null);
  const [count, setCount] = useState<{ n: number; on: number } | null>(null);
  useEffect(() => {
    if (!enabled) return;
    let alive = true;
    let stop: (() => void) | undefined;
    onDevicesChanged((next) => alive && setState(next))
      .then((unlisten) => (alive ? (stop = unlisten) : unlisten()))
      .catch(() => undefined);
    identity
      .devicesState()
      .then((current) => alive && current && setState(current))
      .catch(() => undefined);
    return () => {
      alive = false;
      stop?.();
    };
  }, [enabled]);

  const ready = enabled && state?.state === 'ready' && state.signedIn && !state.signingIn;
  useEffect(() => {
    if (!ready) return;
    let alive = true;
    identity
      .devicesList()
      .then((list) => {
        if (alive) setCount({ n: list.devices.length, on: list.devices.filter((d) => d.power === 'on').length });
      })
      .catch(() => alive && setCount(null));
    return () => {
      alive = false;
      setCount(null);
    };
  }, [ready, state?.thingeduState]);
  return count;
}

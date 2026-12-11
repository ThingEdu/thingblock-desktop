import { useCallback, useEffect, useRef, useState } from 'react';

import { identity, toIdentityError, type IdentityError } from './identity';

export type CallResult<T> =
  | { status: 'ok'; value: T }
  | { status: 'error'; error: IdentityError }
  | { status: 'cancelled' };

/** After this long a running call offers "Huỷ". */
export const CANCEL_AFTER_MS = 5000;

/** Runs one call at a time and tracks "đang làm…" and the late "Huỷ" button. */
export function useCall() {
  const [busy, setBusy] = useState(false);
  const [slow, setSlow] = useState(false);
  const current = useRef(0);
  const timer = useRef<ReturnType<typeof setTimeout> | undefined>(undefined);
  const mounted = useRef(true);

  useEffect(() => {
    mounted.current = true;
    return () => {
      mounted.current = false;
      clearTimeout(timer.current);
    };
  }, []);

  const finish = useCallback(() => {
    clearTimeout(timer.current);
    if (mounted.current) {
      setBusy(false);
      setSlow(false);
    }
  }, []);

  const run = useCallback(
    async <T,>(call: () => Promise<T>): Promise<CallResult<T>> => {
      const mine = ++current.current;
      setBusy(true);
      setSlow(false);
      clearTimeout(timer.current);
      timer.current = setTimeout(() => {
        if (mounted.current && current.current === mine) setSlow(true);
      }, CANCEL_AFTER_MS);
      try {
        const value = await call();
        if (current.current !== mine) return { status: 'cancelled' };
        finish();
        return { status: 'ok', value };
      } catch (e) {
        if (current.current !== mine) return { status: 'cancelled' };
        finish();
        const error = toIdentityError(e);
        return error.code === 'cancelled' ? { status: 'cancelled' } : { status: 'error', error };
      }
    },
    [finish],
  );

  /** "Huỷ": stop waiting and make the shell drop whatever the call brings back. */
  const cancel = useCallback(() => {
    current.current++;
    finish();
    identity.cancel().catch(() => undefined);
  }, [finish]);

  return { busy, slow, run, cancel };
}

/** Seconds left of a wait, counting down once a second. */
export function useCountdown() {
  const [left, setLeft] = useState(0);
  useEffect(() => {
    if (left <= 0) return;
    const id = setTimeout(() => setLeft((n) => n - 1), 1000);
    return () => clearTimeout(id);
  }, [left]);
  return { left, start: setLeft };
}

export const clock = (seconds: number) =>
  `${Math.floor(seconds / 60)}:${String(seconds % 60).padStart(2, '0')}`;

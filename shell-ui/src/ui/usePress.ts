import { useCallback, useEffect, useRef, useState } from 'react';

export type Press = () => void | Promise<unknown>;

/**
 * One send at a time: while the promise returned by `action` is running, further presses are
 * ignored. The lock is a ref, so a double click that lands before the next render is caught too.
 */
export function usePress(action: Press | undefined) {
  const latest = useRef(action);
  latest.current = action;
  const locked = useRef(false);
  const alive = useRef(true);
  const [pending, setPending] = useState(false);

  useEffect(() => {
    alive.current = true;
    return () => {
      alive.current = false;
    };
  }, []);

  const press = useCallback(() => {
    if (locked.current) return;
    const result = latest.current?.();
    if (!(result instanceof Promise)) return;
    locked.current = true;
    setPending(true);
    const done = () => {
      locked.current = false;
      if (alive.current) setPending(false);
    };
    result.then(done, (error: unknown) => {
      done();
      // The caller owns what the person sees; this only keeps the failure visible to us.
      console.error(error);
    });
  }, []);

  return { pending, press };
}

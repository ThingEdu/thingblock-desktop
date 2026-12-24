import { useEffect, useState } from 'react';

import { GUEST, identity, onEditorOpen, onIdentityChanged, type IdentityState } from './identity';

/** While the shell restores, the state is also asked for: an event must not be the only way out. */
export const RESTORE_POLL_MS = 1000;

/** The session as the shell reports it, kept current from `identity://changed`. */
export function useIdentity(): IdentityState {
  // Until the shell has answered, a kept session is still possible: offer no sign-in yet.
  const [state, setState] = useState<IdentityState>({ ...GUEST, restoring: true });
  useEffect(() => {
    let alive = true;
    let stop: (() => void) | undefined;
    // Subscribe first, then read: a change between the two is not lost.
    onIdentityChanged((next) => alive && setState(next))
      .then((unlisten) => {
        if (alive) stop = unlisten;
        else unlisten();
      })
      .catch(() => undefined);
    identity
      .state()
      .then((current) => alive && setState(current))
      .catch(() => undefined);
    return () => {
      alive = false;
      stop?.();
    };
  }, []);
  const restoring = state.restoring === true;
  useEffect(() => {
    if (!restoring) return;
    let alive = true;
    const timer = setInterval(
      () =>
        identity
          .state()
          .then((current) => alive && setState((shown) => (shown.restoring ? current : shown)))
          .catch(() => undefined),
      RESTORE_POLL_MS,
    );
    return () => {
      alive = false;
      clearInterval(timer);
    };
  }, [restoring]);
  return state;
}

/** Whether the programming window exists right now. */
export function useEditorOpen(): boolean {
  const [open, setOpen] = useState(false);
  useEffect(() => {
    let alive = true;
    let stop: (() => void) | undefined;
    onEditorOpen((next) => alive && setOpen(next))
      .then((unlisten) => {
        if (alive) stop = unlisten;
        else unlisten();
      })
      .catch(() => undefined);
    identity
      .editorIsOpen()
      .then((current) => alive && setOpen(current))
      .catch(() => undefined);
    return () => {
      alive = false;
      stop?.();
    };
  }, []);
  return open;
}

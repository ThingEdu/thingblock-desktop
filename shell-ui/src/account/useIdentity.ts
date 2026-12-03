import { useEffect, useState } from 'react';

import { GUEST, identity, onEditorOpen, onIdentityChanged, type IdentityState } from './identity';

/** The session as the shell reports it, kept current from `identity://changed`. */
export function useIdentity(): IdentityState {
  const [state, setState] = useState<IdentityState>(GUEST);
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

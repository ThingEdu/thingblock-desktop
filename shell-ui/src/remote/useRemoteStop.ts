import { invoke } from '@tauri-apps/api/core';
import { listen } from '@tauri-apps/api/event';
import { useEffect } from 'react';

import { stopRobots } from './session';

/** The shell asks for a stop: it is quitting (and waits), or its window lost the keyboard. */
export const STOP_EVENT = 'shell://remote-stop';

/** Kept on the whole window, not on the screen, so a quit is answered wherever the person is. */
export function useRemoteStop(): void {
  useEffect(() => {
    let alive = true;
    let off: (() => void) | undefined;
    listen<boolean>(STOP_EVENT, (event) => {
      void stopRobots().finally(() => {
        // `true`: the shell is holding the quit until this answer.
        if (event.payload === true) invoke('remote_stopped').catch(() => undefined);
      });
    })
      .then((unlisten) => (alive ? (off = unlisten) : unlisten()))
      .catch(() => undefined);
    const leaving = () => void stopRobots();
    window.addEventListener('pagehide', leaving);
    window.addEventListener('beforeunload', leaving);
    return () => {
      alive = false;
      off?.();
      window.removeEventListener('pagehide', leaving);
      window.removeEventListener('beforeunload', leaving);
    };
  }, []);
}

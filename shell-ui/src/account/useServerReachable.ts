import { useEffect, useState } from 'react';

import { identity } from './identity';

/** How soon the service is asked again: while it does not answer, and while it does. */
export const UNREACHABLE_RETRY_MS = 10_000;
export const REACHABLE_RECHECK_MS = 60_000;

/**
 * Whether the account service answers, looked at while the front page is up: a computer can be
 * on a network and still not reach it. Only the shell's own "no" counts.
 */
export function useServerReachable(online: boolean): boolean {
  const [reachable, setReachable] = useState(true);
  useEffect(() => {
    if (!online) return;
    let alive = true;
    let timer: ReturnType<typeof setTimeout> | undefined;
    const look = async () => {
      const answers = (await identity.serverReachable().catch(() => true)) !== false;
      if (!alive) return;
      setReachable(answers);
      timer = setTimeout(look, answers ? REACHABLE_RECHECK_MS : UNREACHABLE_RETRY_MS);
    };
    void look();
    return () => {
      alive = false;
      clearTimeout(timer);
    };
  }, [online]);
  return reachable;
}

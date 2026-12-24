import { useCallback, useEffect, useRef, useState } from 'react';

import { problemCode, projects, type ProjectRow } from './api';

/**
 * `off`: the server has no saved projects (or this build no account server), so nothing of them is
 * shown. `loading` also before the first answer.
 */
export type ProjectListing =
  | { kind: 'loading' }
  | { kind: 'off' }
  | { kind: 'offline' }
  | { kind: 'error' }
  | { kind: 'rows'; rows: ProjectRow[]; canSave: boolean };

/** An answer later than this is not waited for: the screen offers another try. */
export const LIST_WAIT_MS = 30_000;

/**
 * The list of the signed-in person. It is read whenever `place` changes to a screen that shows it
 * (also when the home window comes back to the front) and on `reload`; nothing of one account
 * stays for the next.
 */
export function useProjects(account: string | null, place: 'home' | 'projects' | null, offline: boolean) {
  const [held, setHeld] = useState<{ account: string | null; listing: ProjectListing }>({
    account,
    listing: { kind: 'loading' },
  });
  const [round, setRound] = useState(0);
  // Only the newest read may answer: an older one, or one of another account, is left out.
  const latest = useRef(0);

  useEffect(() => {
    const mine = ++latest.current;
    if (!account || !place || offline) return;
    const put = (listing: ProjectListing) => {
      if (mine === latest.current) setHeld({ account, listing });
    };
    const gaveUp = setTimeout(() => put({ kind: 'error' }), LIST_WAIT_MS);
    projects
      .list()
      .finally(() => clearTimeout(gaveUp))
      .then((list) =>
        put(
          Array.isArray(list?.projects)
            ? { kind: 'rows', rows: list.projects, canSave: list.canSave === true }
            : { kind: 'off' },
        ),
      )
      .catch((error) => {
        const code = problemCode(error);
        put({ kind: code === 'off' ? 'off' : code === 'offline' ? 'offline' : 'error' });
      });
  }, [account, place, offline, round]);

  const reload = useCallback(() => {
    setHeld((now) => (now.listing.kind === 'rows' ? now : { ...now, listing: { kind: 'loading' } }));
    setRound((n) => n + 1);
  }, []);

  const known: ProjectListing = held.account === account ? held.listing : { kind: 'loading' };
  // Without a network nothing is asked; what the server said about having the feature stays.
  const listing: ProjectListing = offline && known.kind !== 'off' ? { kind: 'offline' } : known;
  return { listing, reload };
}

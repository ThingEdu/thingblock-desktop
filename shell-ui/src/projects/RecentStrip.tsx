import { t, useLang } from '../i18n';
import { Icon, LinkButton, usePress } from '../ui';
import type { ProjectRow } from './api';
import type { ProjectListing } from './useProjects';

const SHOWN = 3;

function Chip({ row, onOpen }: { row: ProjectRow; onOpen: (row: ProjectRow) => Promise<void> }) {
  const { pending, press } = usePress(() => onOpen(row));
  return (
    <button type="button" className="te-recent-chip" disabled={pending} title={row.title} onClick={press}>
      <Icon name="cloud" size={16} />
      <span>{row.title}</span>
    </button>
  );
}

/** The thin row of the home screen: the three newest projects and the way to all of them. */
export function RecentStrip({
  listing,
  onOpen,
  onAll,
}: {
  listing: ProjectListing;
  onOpen: (row: ProjectRow) => Promise<void>;
  onAll: () => void;
}) {
  useLang();
  const rows = listing.kind === 'rows' ? listing.rows.slice(0, SHOWN) : [];
  // Nothing to say yet, or nothing saved: no empty box on the home screen.
  if (listing.kind !== 'offline' && rows.length === 0) return null;
  return (
    <section className="te-card te-recent" aria-label={t('projects.recent')}>
      <h2>{t('projects.recent')}</h2>
      {listing.kind === 'offline' ? (
        <p>{t('projects.recent.offline')}</p>
      ) : (
        <>
          <div className="te-recent-list">
            {rows.map((row) => (
              <Chip key={row.id} row={row} onOpen={onOpen} />
            ))}
          </div>
          <LinkButton className="te-recent-all" onPress={onAll}>
            {t('projects.all')}
            <Icon name="arrow" size={14} />
          </LinkButton>
        </>
      )}
    </section>
  );
}

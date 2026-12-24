import { t, useLang } from './i18n';
import { EmptyState, NavBar, useEscape } from './ui';

/** Holds the place of Thing Remote until its driving screen is built (T-439). */
export function RemoteScreen({ onBack }: { onBack: () => void }) {
  useLang();
  useEscape(onBack);
  return (
    <>
      <NavBar backLabel={t('common.back')} onBack={onBack} title={t('home.tile.remote')} />
      <EmptyState icon="car" title={t('remote.soon')} hint={t('remote.sub')} />
    </>
  );
}

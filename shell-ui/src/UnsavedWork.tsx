import { t, useLang } from './i18n';
import { Button } from './ui';

/** The programming window of a session that ran out is still there: the way back to the work. */
export function UnsavedWork({ onBack }: { onBack: () => Promise<void> }) {
  useLang();
  return (
    <>
      <p>{t('session.unsaved')}</p>
      <Button variant="secondary" onPress={onBack}>
        {t('session.backToEditor')}
      </Button>
    </>
  );
}

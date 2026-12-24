import { useEffect, useState, useSyncExternalStore } from 'react';

import { identity } from './account/identity';

import { SignInPanel, type CardView } from './account/SignInPanel';
import { useServerReachable } from './account/useServerReachable';
import { setLang, t, useLang } from './i18n';
import { LANGUAGES } from './languages';
import { PRODUCTS } from './products';
import { UnsavedWork } from './UnsavedWork';
import { Brand, Button, DeviceBand, Icon, Menu, NetworkBanner, ProductCard, Products, Split } from './ui';

function watchNetwork(changed: () => void) {
  window.addEventListener('online', changed);
  window.addEventListener('offline', changed);
  return () => {
    window.removeEventListener('online', changed);
    window.removeEventListener('offline', changed);
  };
}

/** How long the kept session is waited for before the screen says why and offers a way on. */
export const RESTORE_PATIENCE_MS = 6000;

function Restoring() {
  useLang();
  const [long, setLong] = useState(false);
  useEffect(() => {
    const timer = setTimeout(() => setLong(true), RESTORE_PATIENCE_MS);
    return () => clearTimeout(timer);
  }, []);
  return (
    <div className="te-restoring" role="status">
      <p>{t('session.restoring')}</p>
      {long && (
        <>
          {/* On macOS an update of an ad-hoc signed app asks for the Keychain password. */}
          <p className="te-note">{t('session.restoring.long')}</p>
          <Button onPress={() => identity.restoreSkip()}>{t('session.restoring.signIn')}</Button>
        </>
      )}
    </div>
  );
}

/** Nobody is signed in: the three products and the devices are introduced, nothing of them opens. */
export function GuestScreen({
  devices,
  restoring,
  card,
  onCard,
  expiredEmail,
  disabled,
  ended,
  editorOpen,
  onBackToEditor,
  toast,
}: {
  /** The build has class devices. */
  devices: boolean;
  /** The kept session is still being looked for: no sign-in is offered yet. */
  restoring: boolean;
  card: CardView;
  onCard: (view: CardView) => void;
  expiredEmail: string;
  disabled: boolean;
  /** A session ran out; the sentence stays until the next sign-in. */
  ended: boolean;
  /** The programming window of that session is still open. */
  editorOpen: boolean;
  onBackToEditor: () => Promise<void>;
  toast: (text: string) => void;
}) {
  const lang = useLang();
  const network = useSyncExternalStore(watchNetwork, () => navigator.onLine);
  const reachable = useServerReachable(network);
  const online = network && reachable;
  return (
    <Split
      hero={
        <>
          <Brand />
          <div>
            <p className="te-hero-eyebrow">{t('home.hero.eyebrow')}</p>
            <h2>{t('home.hero.title')}</h2>
          </div>
          <Products>
            {PRODUCTS.map((p) => (
              <ProductCard key={p.id} art={p.art} tone={p.tone} name={t(p.name)} line={t(p.line)} />
            ))}
          </Products>
          {devices && <DeviceBand title={t('band.title')} line={t('band.intro')} />}
        </>
      }
      tools={
        <>
          {!online && <NetworkBanner>{t('home.offline')}</NetworkBanner>}
          <Menu
            trigger={
              <>
                <Icon name="globe" size={16} />
                {LANGUAGES.find((l) => l.value === lang)!.label}
              </>
            }
            options={LANGUAGES}
            value={lang}
            onSelect={setLang}
          />
        </>
      }
    >
      {/* A switched-off account has its own sentence in the sign-in column. */}
      {ended && (!disabled || editorOpen) && (
        <div className="te-session-ended" role="status">
          {!disabled && <p>{t('session.ended')}</p>}
          {editorOpen && <UnsavedWork onBack={onBackToEditor} />}
        </div>
      )}
      {restoring ? (
        <Restoring />
      ) : (
        <SignInPanel
          view={card}
          onView={onCard}
          expiredEmail={expiredEmail}
          disabled={disabled}
          offline={!online}
          toast={toast}
        />
      )}
    </Split>
  );
}

import { useEffect, useRef, useState } from 'react';
import { flushSync } from 'react-dom';

import { AccountScreen, displayName } from './account/AccountScreen';
import { identity, onDevicesChanged, type NotebookResult } from './account/identity';
import { SignInPanel, type CardView } from './account/SignInPanel';
import { useEditorOpen, useIdentity } from './account/useIdentity';
import { LOGIN_INPUT_ID } from './account/views';
import { DevicesScreen } from './devices';
import { onLanguageChosen, openEditor, setHomeLanguage } from './host';
import { setLang, t, useLang } from './i18n';
import { LANGUAGES } from './languages';
import { visibleTiles, type Capabilities } from './tiles';
import { Avatar, HomeLayout, Menu, NetworkBanner, Tile, TopBar, useToast } from './ui';

type Dest = 'notebook' | 'devices';

/** What to tell the person after the Notebook tile was pressed. */
function notebookNotice(result: NotebookResult): string | null {
  if (result.opened !== 'none') {
    const tail =
      result.notice === 'rate_limited'
        ? ` ${t('home.notebook.retryAfter', { n: Math.max(1, result.retryAfterSec ?? 60) })}`
        : '';
    return `${t('home.notebook.opened')}${tail}`;
  }
  if (result.notice === 'browser') return t('home.notebook.noBrowser');
  if (result.notice === 'not_configured') return t('home.notebook.notConfigured');
  return null;
}

/** Which tiles this build can show; the Devices one comes and goes with the device service. */
function useCapabilities(): Capabilities {
  // Until the shell answers, only the tile that always works.
  const [caps, setCaps] = useState<Capabilities>({ devices: false, notebook: false });
  useEffect(() => {
    const load = () =>
      identity
        .capabilities()
        .then((c) => c && setCaps(c))
        .catch(() => undefined);
    load();
    let alive = true;
    let stop: (() => void) | undefined;
    onDevicesChanged(() => alive && void load())
      .then((unlisten) => (alive ? (stop = unlisten) : unlisten()))
      .catch(() => undefined);
    return () => {
      alive = false;
      stop?.();
    };
  }, []);
  return caps;
}

export function App() {
  const lang = useLang();
  useEffect(() => {
    setHomeLanguage(lang).catch(() => undefined);
  }, [lang]);
  // The "Ngôn ngữ" entry of the system menu.
  useEffect(() => {
    let alive = true;
    let stop: (() => void) | undefined;
    onLanguageChosen((chosen) => alive && setLang(chosen))
      .then((unlisten) => (alive ? (stop = unlisten) : unlisten()))
      .catch(() => undefined);
    return () => {
      alive = false;
      stop?.();
    };
  }, []);

  const identityState = useIdentity();
  const editorOpen = useEditorOpen();
  const caps = useCapabilities();
  const { toast, showToast } = useToast();
  const [screen, setScreen] = useState<'home' | 'devices' | 'account'>('home');
  const [card, setCard] = useState<CardView>({ name: 'login' });
  // A tile pressed as a guest runs once, right after the sign-in.
  const pending = useRef<Dest | null>(null);
  const openingNotebook = useRef(false);

  const state = identityState.state;
  const signedIn = state === 'signed_in' || state === 'offline';
  const offline = state === 'offline';
  const expired = state === 'expired';
  const tiles = visibleTiles(caps, identityState);

  const runNotebook = async () => {
    if (openingNotebook.current) return;
    openingNotebook.current = true;
    try {
      const notice = notebookNotice(await identity.openNotebook());
      if (notice) showToast(notice);
    } catch {
      showToast(t('home.notebook.failed'));
    } finally {
      // The server allows 10 hand-offs per 15 minutes: no double presses.
      setTimeout(() => (openingNotebook.current = false), 3000);
    }
  };

  useEffect(() => {
    if (state === 'signed_in') {
      setCard({ name: 'login' });
      const dest = pending.current;
      pending.current = null;
      if (dest === 'notebook') void runNotebook();
      else if (dest === 'devices' && identityState.kind !== 'student') setScreen('devices');
    } else if (state !== 'offline') {
      setScreen('home');
    }
    if (state === 'expired') {
      setCard({ name: 'login' });
      if (identityState.reason !== 'disabled') showToast(t('session.ended'));
    }
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [state]);

  const openThingBlock = async () => {
    try {
      await openEditor();
    } catch {
      showToast(t('home.editorFailed'));
    }
  };

  const press = (dest: Dest) => {
    if (!signedIn) {
      pending.current = dest;
      flushSync(() => setCard((view) => (view.name === 'login' ? view : { name: 'login' })));
      document.getElementById(LOGIN_INPUT_ID)?.focus();
    } else if (dest === 'devices') {
      setScreen('devices');
    } else {
      void runNotebook();
    }
  };

  const locked = signedIn ? undefined : t('home.tile.lock');
  // The tiles under ThingBlock share a row; one alone takes all of it.
  const alone = tiles.length === 2;

  let body;
  if (signedIn && screen === 'devices' && identityState.kind !== 'student') {
    body = <DevicesScreen onBack={() => setScreen('home')} />;
  } else if (signedIn && screen === 'account') {
    body = (
      <AccountScreen
        state={identityState}
        editorOpen={editorOpen}
        onBack={() => setScreen('home')}
        onSignedOut={() => {
          pending.current = null;
          setScreen('home');
        }}
      />
    );
  } else {
    body = (
      <>
        <TopBar
          center={offline ? <NetworkBanner>{t('home.offline')}</NetworkBanner> : undefined}
          right={
            signedIn ? (
              <Avatar name={displayName(identityState)} label={t('account.label')} onPress={() => setScreen('account')} />
            ) : (
              <Menu
                trigger={LANGUAGES.find((l) => l.value === lang)!.label}
                options={LANGUAGES}
                value={lang}
                onSelect={setLang}
              />
            )
          }
        />
        <HomeLayout
          signedIn={signedIn}
          tiles={
            <>
              <Tile icon="blocks" name={t('home.tile.thingblock')} wide onPress={openThingBlock} />
              {tiles.includes('devices') && (
                <Tile
                  icon="hub"
                  name={t('home.tile.devices')}
                  wide={alone}
                  disabled={offline}
                  lockedLabel={locked}
                  onPress={() => press('devices')}
                />
              )}
              {tiles.includes('notebook') && (
                <Tile
                  icon="book"
                  name={t('home.tile.notebook')}
                  external
                  wide={alone}
                  disabled={offline}
                  lockedLabel={locked}
                  onPress={() => press('notebook')}
                />
              )}
            </>
          }
          aside={
            signedIn ? undefined : (
              <SignInPanel
                view={card}
                onView={setCard}
                expiredEmail={expired ? (identityState.email ?? '') : ''}
                disabled={expired && identityState.reason === 'disabled'}
                toast={showToast}
              />
            )
          }
        />
      </>
    );
  }

  return (
    <div className="te-root">
      {body}
      {toast}
    </div>
  );
}

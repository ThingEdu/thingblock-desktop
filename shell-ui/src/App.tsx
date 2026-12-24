import { useEffect, useRef, useState } from 'react';

import { AccountScreen, displayName } from './account/AccountScreen';
import { identity, onDevicesChanged, type NotebookResult } from './account/identity';
import type { CardView } from './account/SignInPanel';
import { useEditorOpen, useIdentity } from './account/useIdentity';
import { DevicesScreen } from './devices';
import { GuestScreen } from './GuestScreen';
import { HomeScreen } from './HomeScreen';
import { onLanguageChosen, openEditor, setHomeLanguage } from './host';
import { setLang, t, useLang } from './i18n';
import { PRODUCTS, type ProductId } from './products';
import { RemoteScreen } from './remote';
import { visibleTiles, type Capabilities } from './tiles';
import { AccountCard, Brand, ClockBar, Frame, NavGroup, NavItem, NetworkBanner, Sidebar, useToast } from './ui';

type Screen = 'home' | 'devices' | 'remote' | 'account';

/** What to tell the person after Thing Notebook was pressed. */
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

/** What this build can show; the class devices come and go with the device service. */
function useCapabilities(): Capabilities {
  // Until the shell answers, only what is always there.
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
  const [screen, setScreen] = useState<Screen>('home');
  const [card, setCard] = useState<CardView>({ name: 'login' });
  const openingNotebook = useRef(false);
  // The session ran out with the programming window open: said again after the next sign-in, with
  // the way back, until that window is closed.
  const [leftOpen, setLeftOpen] = useState(false);

  const state = identityState.state;
  // A kept session without a network is still a sign-in.
  const signedIn = state === 'signed_in' || state === 'offline';
  const offline = state === 'offline';
  const expired = state === 'expired';
  const tiles = visibleTiles(caps, identityState);

  useEffect(() => {
    if (!editorOpen) setLeftOpen(false);
    else if (expired) setLeftOpen(true);
  }, [editorOpen, expired]);

  useEffect(() => {
    if (state === 'signed_in') setCard({ name: 'login' });
    else if (state !== 'offline') setScreen('home');
    if (state === 'expired') setCard({ name: 'login' });
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [state]);

  const openThingBlock = async () => {
    try {
      await openEditor();
    } catch {
      showToast(t('home.editorFailed'));
    }
  };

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

  const open = (id: ProductId) => {
    if (id === 'thingblock') return openThingBlock();
    if (id === 'notebook') return runNotebook();
    setScreen('remote');
  };

  if (!signedIn) {
    return (
      <div className="te-root">
        <GuestScreen
          devices={caps.devices}
          restoring={identityState.restoring === true && state === 'guest'}
          card={card}
          onCard={setCard}
          expiredEmail={expired ? (identityState.email ?? '') : ''}
          disabled={expired && identityState.reason === 'disabled'}
          ended={expired}
          editorOpen={editorOpen}
          onBackToEditor={openThingBlock}
          toast={showToast}
        />
        {toast}
      </div>
    );
  }

  const home = () => setScreen('home');
  // A screen that is no longer offered (the service stopped, a student account) falls back home.
  const shown: Screen = screen === 'devices' && !tiles.includes('devices') ? 'home' : screen;
  let body;
  if (shown === 'devices') {
    body = <DevicesScreen onBack={home} />;
  } else if (shown === 'remote') {
    body = <RemoteScreen onBack={home} />;
  } else if (shown === 'account') {
    body = <AccountScreen state={identityState} editorOpen={editorOpen} onBack={home} onSignedOut={home} />;
  } else {
    body = (
      <HomeScreen
        tiles={tiles}
        offline={offline}
        onProduct={open}
        onDevices={() => setScreen('devices')}
        onBackToEditor={leftOpen && editorOpen ? openThingBlock : undefined}
      />
    );
  }

  const sidebar = (
    <Sidebar>
      <Brand sub="Desktop" />
      <AccountCard
        name={displayName(identityState)}
        detail={t('login.account')}
        label={t('account.label')}
        onPress={() => setScreen('account')}
      />
      <NavGroup>
        <NavItem icon="home" current={shown === 'home'} onPress={home}>
          {t('nav.home')}
        </NavItem>
      </NavGroup>
      <NavGroup title={t('products.title')}>
        {PRODUCTS.filter((p) => tiles.includes(p.id)).map((p) => (
          <NavItem
            key={p.id}
            icon={p.icon}
            external={p.external}
            current={shown === p.id}
            disabled={p.id === 'notebook' && offline}
            onPress={() => open(p.id)}
          >
            {t(p.name)}
          </NavItem>
        ))}
      </NavGroup>
      {tiles.includes('devices') && (
        <NavGroup title={t('home.tile.devices')}>
          <NavItem icon="devices" current={shown === 'devices'} disabled={offline} onPress={() => setScreen('devices')}>
            {t('band.title')}
          </NavItem>
        </NavGroup>
      )}
    </Sidebar>
  );

  return (
    <div className="te-root">
      <Frame
        sidebar={sidebar}
        topbar={
          <ClockBar
            locale={lang === 'vi' ? 'vi-VN' : 'en-GB'}
            right={offline ? <NetworkBanner>{t('home.offline')}</NetworkBanner> : undefined}
          />
        }
      >
        {body}
      </Frame>
      {toast}
    </div>
  );
}

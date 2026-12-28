import { Fragment, useEffect, useRef, useState } from 'react';

import { AccountScreen, displayName } from './account/AccountScreen';
import { identity, onDevicesChanged, type LocationRow as Location, type NotebookResult } from './account/identity';
import type { CardView } from './account/SignInPanel';
import { useEditorOpen, useIdentity } from './account/useIdentity';
import { AddButton, ClassOverview, DevicesScreen, notOpen, powerOf } from './devices';
import { GuestScreen } from './GuestScreen';
import { HomeScreen } from './HomeScreen';
import { onHomeVisible, onLanguageChosen, openEditor, setHomeLanguage } from './host';
import { setLang, t, useLang } from './i18n';
import { PRODUCTS, type ProductId } from './products';
import { onHomeTarget, problemCode, projects as projectsApi, type HomeTarget, type ProjectRow } from './projects/api';
import { NewProjectButton, ProjectsScreen } from './projects/ProjectsScreen';
import { RecentStrip } from './projects/RecentStrip';
import { useProjects } from './projects/useProjects';
import { RemoteScreen } from './remote/RemoteScreen';
import { stopRobots } from './remote/session';
import { useRemoteStop } from './remote/useRemoteStop';
import { visibleTiles, type Capabilities } from './tiles';
import { useClassDevices } from './useClassDevices';
import {
  AccountCard,
  Brand,
  ClockBar,
  Frame,
  IconButton,
  NavGroup,
  NavItem,
  NetworkBanner,
  Sidebar,
  useToast,
} from './ui';

type Screen = 'home' | 'devices' | 'projects' | 'remote' | 'account';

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

function useHomeVisible(): boolean {
  // The shell starts with home on screen and says when that changes.
  const [visible, setVisible] = useState(true);
  useEffect(() => {
    let alive = true;
    let stop: (() => void) | undefined;
    onHomeVisible((next) => alive && setVisible(next))
      .then((unlisten) => (alive ? (stop = unlisten) : unlisten()))
      .catch(() => undefined);
    return () => {
      alive = false;
      stop?.();
    };
  }, []);
  return visible;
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

  useRemoteStop();
  const identityState = useIdentity();
  const editorOpen = useEditorOpen();
  const homeVisible = useHomeVisible();
  const caps = useCapabilities();
  const { toast, showToast } = useToast();
  const [screen, setScreen] = useState<Screen>('home');
  const [card, setCard] = useState<CardView>({ name: 'login' });
  const openingNotebook = useRef(false);
  const [adding, setAdding] = useState(false);
  // The session ran out with the programming window open: said again after the next sign-in, with
  // the way back, until that window is closed.
  const [leftOpen, setLeftOpen] = useState(false);

  const state = identityState.state;
  // A kept session without a network is still a sign-in.
  const signedIn = state === 'signed_in' || state === 'offline';
  const offline = state === 'offline';
  const expired = state === 'expired';
  const tiles = visibleTiles(caps, identityState);
  // A screen that is no longer offered (the service stopped, a student account) falls back home.
  const shown: Screen = screen === 'devices' && !tiles.includes('devices') ? 'home' : screen;
  // The list is read for the Devices screen, and for the sidebar and home strip when there is a
  // network; it is read again and again only while one of the two is in front: in the first seconds
  // after a sign-in the service may not have the devices yet.
  const hasDevices = signedIn && tiles.includes('devices');
  const devices = useClassDevices(
    hasDevices && (!offline || shown === 'devices'),
    (shown === 'devices' || shown === 'home') && homeVisible,
    shown === 'devices' && homeVisible,
  );
  useEffect(() => {
    if (shown !== 'devices') setAdding(false);
  }, [shown]);
  const { moved, clearMoved } = devices;
  useEffect(() => {
    if (!moved) return;
    showToast(t('devices.location.moved', { name: moved }));
    clearMoved();
  }, [moved, clearMoved, showToast]);
  const listed = hasDevices && devices.listing.kind === 'rows' ? devices.listing : null;
  // Read when the home screen or the list is looked at; coming back from ThingBlock reads again.
  const saved = useProjects(
    signedIn ? (identityState.sub ?? identityState.email ?? identityState.displayName ?? '?') : null,
    homeVisible && (screen === 'home' || screen === 'projects') ? screen : null,
    offline,
  );
  const hasProjects = signedIn && saved.listing.kind !== 'off' && saved.listing.kind !== 'loading';
  const [opening, setOpening] = useState<string | null>(null);
  // Only the newest open may end what is on screen.
  const openRound = useRef(0);
  const [target, setTarget] = useState<{ to: HomeTarget } | null>(null);
  useEffect(() => {
    let alive = true;
    let stop: (() => void) | undefined;
    onHomeTarget((to) => alive && setTarget({ to }))
      .then((unlisten) => (alive ? (stop = unlisten) : unlisten()))
      .catch(() => undefined);
    return () => {
      alive = false;
      stop?.();
    };
  }, []);
  // What the programming window asked for; a signed-out screen already offers the sign-in.
  useEffect(() => {
    if (!target) return;
    setTarget(null);
    if (signedIn && (target.to === 'devices' || target.to === 'projects')) setScreen(target.to);
  }, [target, signedIn]);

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
    // Stop first; leaving the Remote also frees the robot for the programming window.
    await stopRobots();
    setScreen((now) => (now === 'remote' ? 'home' : now));
    try {
      await openEditor();
    } catch {
      showToast(t('home.editorFailed'));
    }
  };

  const runNotebook = async () => {
    if (openingNotebook.current) return;
    openingNotebook.current = true;
    void stopRobots();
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

  const openProject = async (row: ProjectRow) => {
    await stopRobots();
    const round = ++openRound.current;
    setOpening(row.title);
    // The list says so in its own place; the home strip has none.
    if (screen === 'home') showToast(t('projects.opening', { title: row.title }));
    try {
      await projectsApi.open(row.id, row.title);
    } catch (error) {
      const code = problemCode(error);
      // The window of the previous person stayed open: the shell has already brought it forward.
      if (code !== 'other_account' && code !== 'cancelled') {
        showToast(t(code === 'PROJECT_NOT_FOUND' ? 'projects.gone' : 'projects.openFailed'));
        saved.reload();
      }
    } finally {
      if (round === openRound.current) setOpening(null);
    }
  };

  const cancelOpen = async () => {
    openRound.current++;
    setOpening(null);
    await projectsApi.cancelOpen();
  };

  const program = async (id: string) => {
    await stopRobots();
    try {
      await identity.devicesProgram(id);
    } catch {
      showToast(t('home.editorFailed'));
    }
  };

  const chooseLocation = (to: Location) =>
    void devices.choose(to).catch(() => showToast(t('devices.location.failed')));

  const open = (id: ProductId) => {
    if (id === 'thingblock') return openThingBlock();
    if (id === 'notebook') return runNotebook();
    setScreen('remote');
  };

  if (!signedIn) {
    return (
      <div className="te-root">
        <GuestScreen
          devices={caps.devices || caps.devicesBundled === true}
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
  let body;
  if (shown === 'devices') {
    body = <DevicesScreen devices={devices} onBack={home} onProgram={program} onChoose={chooseLocation} onToast={showToast} adding={adding} onAdding={setAdding} canRename={caps.deviceRename === true} />;
  } else if (shown === 'projects') {
    body = (
      <ProjectsScreen
        listing={saved.listing}
        onBack={home}
        onReload={saved.reload}
        onOpen={openProject}
        onStartEditor={openThingBlock}
        opening={opening}
        onCancelOpen={cancelOpen}
        toast={showToast}
      />
    );
  } else if (shown === 'remote') {
    body = <RemoteScreen onBack={home} onOpenEditor={openThingBlock} editorOpen={editorOpen} />;
  } else if (shown === 'account') {
    body = <AccountScreen state={identityState} onBack={home} onSignedOut={home} />;
  } else {
    const known = listed && !offline ? listed.rows : null;
    const closed = known !== null && notOpen(known, devices.places);
    const count =
      known && !closed ? { n: known.length, on: known.filter((d) => powerOf(d) === 'on').length } : null;
    body = (
      <HomeScreen
        tiles={tiles}
        offline={offline}
        count={count}
        location={known ? devices.places.location : null}
        notOpen={closed}
        noLocations={devices.places.none}
        onProduct={open}
        onDevices={() => setScreen('devices')}
        onBackToEditor={leftOpen && editorOpen ? openThingBlock : undefined}
        recent={
          hasProjects && <RecentStrip listing={saved.listing} onOpen={openProject} onAll={() => setScreen('projects')} />
        }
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
          <Fragment key={p.id}>
            <NavItem
              icon={p.icon}
              external={p.external}
              current={shown === p.id}
              disabled={p.id === 'notebook' && offline}
              onPress={() => open(p.id)}
            >
              {t(p.name)}
            </NavItem>
            {p.id === 'thingblock' && (hasProjects || shown === 'projects') && (
              <NavItem icon="cloud" sub current={shown === 'projects'} onPress={() => setScreen('projects')}>
                {t('projects.title')}
              </NavItem>
            )}
          </Fragment>
        ))}
      </NavGroup>
      {tiles.includes('devices') && (
        <NavGroup label={t('home.tile.devices')}>
          <NavItem icon="devices" current={shown === 'devices'} disabled={offline} onPress={() => setScreen('devices')}>
            {t('band.title')}
          </NavItem>
        </NavGroup>
      )}
      {shown === 'devices' && listed && listed.rows.length > 0 && <ClassOverview rows={listed.rows} />}
    </Sidebar>
  );

  return (
    <div className="te-root">
      <Frame
        sidebar={sidebar}
        topbar={
          <ClockBar
            locale={lang === 'vi' ? 'vi-VN' : 'en-GB'}
            right={
              <>
                {offline && <NetworkBanner>{t('home.offline')}</NetworkBanner>}
                {shown === 'projects' && !offline && !editorOpen && <NewProjectButton onPress={openThingBlock} />}
                {shown === 'devices' && listed && listed.rows.length > 0 && (
                  <IconButton label={t('devices.refresh')} icon="refresh" onPress={devices.refresh} />
                )}
                {shown === 'devices' && listed && devices.places.location && (
                  <AddButton onPress={() => setAdding(true)} />
                )}
              </>
            }
          />
        }
      >
        {body}
      </Frame>
      {toast}
    </div>
  );
}

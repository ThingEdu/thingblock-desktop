import { useEffect, useState, useSyncExternalStore, type PointerEvent, type ReactNode } from 'react';

import { t, useLang, type Key } from '../i18n';
import { Button, Dialog, DIALOG_OPEN_EVENT, EmptyState, Icon, IconButton, LinkButton, useEscape, type IconName } from '../ui';
import { KEY_DIRS, SPEED_MAX, SPEED_MIN, SPEED_STEP, withMotor, type Dir, type Invert, type Wheels } from './drive';
import { MOTORS, type MotorId } from './protocol';
import { RemoteSession, type Snapshot } from './session';
import './remote.css';

/** How often the screen tells the loop it is still there (the loop gives up after 300 ms). */
export const BEAT_MS = 100;

const dialogOpen = () => document.querySelector('[aria-modal="true"]') !== null;

/** Keys, focus and everything that takes the controls away, while a robot can be driven. */
function useDriveKeys(session: RemoteSession) {
  useEffect(() => {
    const down = (e: KeyboardEvent) => {
      // A shortcut (Cmd+Q, Cmd+Tab, …) swallows the key-ups that follow: let go of everything.
      if (e.metaKey || e.ctrlKey || e.altKey) return session.halt();
      if (session.snapshot().phase !== 'ready' || dialogOpen()) return;
      const dir = KEY_DIRS[e.code];
      if (!dir && e.code !== 'Space') return;
      // Arrows must not move the speed slider, Space must not press the focused button.
      e.preventDefault();
      // The system repeats a held key: only a fresh press counts, so nothing resumes by itself.
      if (e.repeat) return;
      if (dir) session.press(`key:${e.code}`, dir);
      else session.brake(true);
    };
    const up = (e: KeyboardEvent) => {
      if (e.code === 'Space') {
        if (session.snapshot().phase === 'ready' && !dialogOpen()) e.preventDefault();
        session.brake(false);
      } else if (KEY_DIRS[e.code]) session.release(`key:${e.code}`);
    };
    const halt = () => session.halt();
    const hidden = () => document.visibilityState === 'hidden' && session.halt();
    // The system menu of a right click eats the key-ups too.
    const menu = (e: Event) => {
      e.preventDefault();
      session.halt();
    };
    window.addEventListener('keydown', down, true);
    window.addEventListener('keyup', up, true);
    window.addEventListener('blur', halt);
    window.addEventListener(DIALOG_OPEN_EVENT, halt);
    window.addEventListener('contextmenu', menu);
    document.addEventListener('visibilitychange', hidden);
    const beat = setInterval(() => session.beat(), BEAT_MS);
    return () => {
      clearInterval(beat);
      window.removeEventListener('keydown', down, true);
      window.removeEventListener('keyup', up, true);
      window.removeEventListener('blur', halt);
      window.removeEventListener(DIALOG_OPEN_EVENT, halt);
      window.removeEventListener('contextmenu', menu);
      document.removeEventListener('visibilitychange', hidden);
    };
  }, [session]);
}

function Pad({ session, dir, label, arrow, on }: { session: RemoteSession; dir: Dir; label: Key; arrow: string; on: boolean }) {
  const source = (e: PointerEvent) => `pointer:${e.pointerId}`;
  const release = (e: PointerEvent) => session.release(source(e));
  return (
    <button
      type="button"
      className="te-pad"
      data-dir={dir}
      aria-pressed={on}
      // Held with the pointer only; the keyboard drives with the arrows.
      onPointerDown={(e) => {
        if (e.button !== 0 || e.ctrlKey || e.metaKey) return;
        e.currentTarget.setPointerCapture?.(e.pointerId);
        session.press(source(e), dir);
      }}
      onPointerUp={release}
      onPointerCancel={release}
      onLostPointerCapture={release}
      // A release the window never heard of.
      onPointerMove={(e) => e.buttons === 0 && release(e)}
    >
      <span aria-hidden="true">{arrow}</span>
      <b>{t(label)}</b>
    </button>
  );
}

const INVERT: Record<Invert, Key> = {
  none: 'remote.invert.none',
  left: 'remote.wheel.left',
  right: 'remote.wheel.right',
  both: 'remote.invert.both',
};

function WheelDialog({ wheels, onChange, onClose }: { wheels: Wheels; onChange: (w: Wheels) => void; onClose: () => void }) {
  const motor = (side: 'left' | 'right') => (
    <label className="te-wheel">
      <span>{t(side === 'left' ? 'remote.wheel.left' : 'remote.wheel.right')}</span>
      <select value={wheels[side]} onChange={(e) => onChange(withMotor(wheels, side, Number(e.target.value) as MotorId))}>
        {MOTORS.map((m) => (
          <option key={m} value={m}>
            {t('remote.motor', { n: m })}
          </option>
        ))}
      </select>
    </label>
  );
  return (
    <Dialog title={t('remote.wheels')} onClose={onClose} actions={[{ label: t('remote.done'), onPress: onClose }]}>
      <div className="te-wheels">
        {motor('left')}
        {motor('right')}
        <label className="te-wheel">
          <span>{t('remote.invert')}</span>
          <select value={wheels.invert} onChange={(e) => onChange({ ...wheels, invert: e.target.value as Invert })}>
            {(Object.keys(INVERT) as Invert[]).map((v) => (
              <option key={v} value={v}>
                {t(INVERT[v])}
              </option>
            ))}
          </select>
        </label>
      </div>
    </Dialog>
  );
}

function Drive({ session, view }: { session: RemoteSession; view: Snapshot }) {
  const pad = (dir: Dir, label: Key, arrow: string) => (
    <Pad session={session} dir={dir} label={label} arrow={arrow} on={view.held.has(dir)} />
  );
  return (
    <div className="te-drive">
      <div className="te-card te-dpad">
        <div className="te-pads">
          {pad('up', 'remote.forward', '↑')}
          {pad('left', 'remote.left', '←')}
          <button type="button" className="te-pad te-pad-stop" onPointerDown={() => session.halt()} onClick={() => session.halt()}>
            <b>{t('remote.stop')}</b>
          </button>
          {pad('right', 'remote.right', '→')}
          {pad('down', 'remote.back', '↓')}
        </div>
      </div>
      <div className="te-drive-side">
        <div className="te-card te-speed">
          <span>{t('remote.speed')}</span>
          <b>{view.speed}%</b>
          <input
            type="range"
            min={SPEED_MIN}
            max={SPEED_MAX}
            step={SPEED_STEP}
            value={view.speed}
            aria-label={t('remote.speed')}
            onChange={(e) => session.setSpeed(Number(e.target.value))}
          />
        </div>
        <div className="te-card te-keys">
          <h2>{t('remote.release')}</h2>
          <p>
            <kbd>↑</kbd>
            <kbd>←</kbd>
            <kbd>↓</kbd>
            <kbd>→</kbd> {t('remote.or')} <kbd>W</kbd>
            <kbd>A</kbd>
            <kbd>S</kbd>
            <kbd>D</kbd>
          </p>
          <p>
            <kbd>{t('remote.space')}</kbd> {t('remote.stops')}
          </p>
        </div>
      </div>
    </div>
  );
}

function State({
  icon,
  tone,
  title,
  hint,
  error,
  actions,
}: {
  icon: IconName;
  tone?: 'warn';
  title: Key;
  hint?: Key;
  error?: boolean;
  actions: ReactNode;
}) {
  return (
    <div className={`te-remote-state${tone ? ' te-remote-warn' : ''}`}>
      <EmptyState icon={icon} error={error} title={t(title)} hint={hint ? t(hint) : undefined} />
      <div className="te-remote-actions">{actions}</div>
    </div>
  );
}

function Robots({ session, view }: { session: RemoteSession; view: Snapshot }) {
  const searching = view.phase === 'scanning';
  return (
    <div className="te-robots">
      {searching && (
        <p role="status" className="te-robots-wait">
          {t('remote.searching')}
        </p>
      )}
      <ul>
        {view.robots.map((robot) => (
          <li key={robot.id}>
            <button type="button" className="te-card te-robot" onClick={() => void session.connect(robot)}>
              <span className="te-iconbox te-iconbox-teal">
                <Icon name="car" size={22} />
              </span>
              <span className="te-grow">
                <b>{robot.name}</b>
                {robot.near && <small>{t('remote.near')}</small>}
              </span>
              <Icon name="arrow" size={18} />
            </button>
          </li>
        ))}
      </ul>
      {searching ? (
        <LinkButton onPress={() => session.cancel()}>{t('login.cancel')}</LinkButton>
      ) : (
        <LinkButton onPress={() => void session.search()}>{t('remote.again')}</LinkButton>
      )}
    </div>
  );
}

function body(session: RemoteSession, view: Snapshot, editorOpen: boolean, onOpenEditor: () => void) {
  const find = () => void session.search();
  // A robot takes one connection: the programming window may be the one holding it.
  const inEditor = editorOpen ? <p className="te-remote-note">{t('remote.editorOpen')}</p> : null;
  switch (view.phase) {
    case 'ready':
      return <Drive session={session} view={view} />;
    case 'scanning':
    case 'list':
      return <Robots session={session} view={view} />;
    case 'linking':
      return (
        <div className="te-remote-state">
          <div className="te-empty" role="status">
            <span className="te-empty-icon">
              <Icon name="bt" size={28} />
            </span>
            <h2>{t('remote.linking', { name: view.robot?.name ?? 'ThingBot' })}</h2>
          </div>
          <div className="te-remote-actions">
            <LinkButton onPress={() => session.cancel()}>{t('login.cancel')}</LinkButton>
          </div>
        </div>
      );
    case 'lost':
      return (
        <State
          icon="wifioff"
          tone="warn"
          error
          title="remote.lost.title"
          hint="remote.lost.hint"
          actions={
            <>
              <LinkButton onPress={find}>{t('remote.other')}</LinkButton>
              <Button onPress={() => void session.reconnect()}>{t('remote.reconnect')}</Button>
            </>
          }
        />
      );
    case 'btoff':
      return (
        <State icon="bt" tone="warn" title="remote.btoff.title" hint="remote.btoff.hint" actions={<Button onPress={find}>{t('devices.retry')}</Button>} />
      );
    case 'denied':
      return (
        <State icon="bt" tone="warn" title="remote.denied.title" hint="remote.denied.hint" actions={<Button onPress={find}>{t('devices.retry')}</Button>} />
      );
    case 'none':
      return (
        <>
          <State icon="car" tone="warn" title="remote.none.title" hint="remote.none.hint" actions={<Button onPress={find}>{t('remote.again')}</Button>} />
          {inEditor}
        </>
      );
    case 'nolink':
      return (
        <State icon="alert" tone="warn" title="remote.nolink.title" hint="remote.nolink.hint" actions={<Button onPress={find}>{t('devices.retry')}</Button>} />
      );
    case 'nofw':
      return (
        <State
          icon="alert"
          tone="warn"
          title="remote.nofw.title"
          hint="remote.nofw.hint"
          actions={
            <>
              <LinkButton onPress={find}>{t('remote.again')}</LinkButton>
              <Button onPress={onOpenEditor}>{t('remote.openEditor')}</Button>
            </>
          }
        />
      );
    default:
      return (
        <>
          <State icon="car" title="remote.pick.title" hint="remote.pick.hint" actions={<Button onPress={find}>{t('remote.find')}</Button>} />
          {inEditor}
        </>
      );
  }
}

function status(view: Snapshot): { text: string; tone: 'gray' | 'ok' | 'bad' } {
  if (view.phase === 'ready') return { text: t('remote.connected', { name: view.robot?.name ?? 'ThingBot' }), tone: 'ok' };
  if (view.phase === 'lost') return { text: t('remote.disconnected'), tone: 'bad' };
  return { text: t(view.phase === 'linking' ? 'remote.connecting' : 'remote.off'), tone: 'gray' };
}

interface Props {
  onBack: () => void;
  onOpenEditor: () => void;
  editorOpen: boolean;
}

function Remote({ session, onBack, onOpenEditor, editorOpen }: Props & { session: RemoteSession }) {
  const view = useSyncExternalStore(session.subscribe, session.snapshot);
  const [setup, setSetup] = useState(false);
  useEscape(onBack);
  useDriveKeys(session);
  useEffect(() => {
    if (view.phase !== 'ready') setSetup(false);
  }, [view.phase]);
  const chip = status(view);
  return (
    <div className="te-content te-remote">
      <div className="te-remote-head">
        <div>
          <h1>{t('home.tile.remote')}</h1>
          <p>{t('remote.sub')}</p>
        </div>
        <span className={`te-chipstate te-chipstate-${chip.tone}`} role="status">
          {chip.text}
        </span>
        <span className="te-grow" />
        {view.phase === 'ready' && (
          <>
            <IconButton label={t('remote.wheels')} icon="gear" tone="ink" onPress={() => setSetup(true)} />
            <LinkButton onPress={() => session.disconnect()}>{t('remote.disconnect')}</LinkButton>
          </>
        )}
      </div>
      {body(session, view, editorOpen, onOpenEditor)}
      {setup && <WheelDialog wheels={view.wheels} onChange={(w) => session.setWheels(w)} onClose={() => setSetup(false)} />}
    </div>
  );
}

/** Thing Remote: pick a robot, drive it with the keys or the buttons. */
export function RemoteScreen(props: Props) {
  useLang();
  // One session per visit; leaving the screen stops the robot and disconnects.
  const [session, setSession] = useState<RemoteSession | null>(null);
  useEffect(() => {
    const made = new RemoteSession();
    setSession(made);
    return () => void made.dispose();
  }, []);
  return session ? <Remote session={session} {...props} /> : null;
}

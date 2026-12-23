import { useEffect, useState } from 'react';

import { PasswordField } from './account/PasswordField';
import { ErrorLine } from './account/parts';

import { Dialog } from './account/Dialog';
import { identity, onDevicesChanged, type DeviceRow, type DevicesState } from './account/identity';
import { t, useLang, type Key } from './i18n';

/** The one line the Devices screen shows about the service (copy table `devices.status.*`). */
export function statusKey(state: DevicesState | null): Key {
  if (!state || state.state === 'starting') return 'devices.status.connecting';
  if (state.state === 'mismatch') return 'devices.status.mismatch';
  if (state.state !== 'ready') return 'devices.status.down';
  if (state.signingIn) return 'devices.status.linking';
  if (state.thingeduState === 'error' || !state.signedIn) return 'devices.status.relogin';
  return 'devices.status.ok';
}

type Rows = { kind: 'loading' } | { kind: 'rows'; rows: DeviceRow[] } | { kind: 'error'; code: string };

const POWER: Record<DeviceRow['power'], Key> = {
  on: 'devices.state.on',
  off: 'devices.state.off',
  unknown: 'devices.state.unknown',
};

/**
 * The shell is signed in but the device service has no account of its own (keys added later, the
 * service restarted, a restored session): the adult types the password once, here. It goes to the
 * service with the shell account's e-mail and is wiped; the shell's own session is never touched.
 */
function PasswordBox({
  onCancel,
  onSubmit,
  retryAfter,
}: {
  onCancel: () => void;
  onSubmit: () => void;
  retryAfter?: number | null;
}) {
  useLang();
  const [password, setPassword] = useState('');
  const [email, setEmail] = useState('');
  const [askEmail, setAskEmail] = useState(false);
  const [problem, setProblem] = useState<Key | null>(null);
  const [busy, setBusy] = useState(false);

  const submit = async (e: React.FormEvent) => {
    e.preventDefault();
    if (busy || !password) return;
    setBusy(true);
    setProblem(null);
    onSubmit();
    const sent = password;
    setPassword('');
    try {
      await identity.devicesSignIn(sent, askEmail ? email : undefined);
      // On success the service's state changes and the list replaces this box.
    } catch (code) {
      if (code === 'need_email') setAskEmail(true);
      else if (code === 'wrong_password') setProblem('devices.password.wrong');
      else setProblem(code === 'busy' ? 'devices.password.busy' : 'devices.status.down');
    } finally {
      setBusy(false);
    }
  };

  return (
    <form onSubmit={submit} noValidate>
      <p>
        <strong>{t('devices.password.title')}</strong>
      </p>
      {askEmail && (
        <div className="field">
          <label htmlFor="devices-email">{t('devices.password.email')}</label>
          <input
            id="devices-email"
            type="email"
            value={email}
            autoComplete="username"
            autoCapitalize="none"
            spellCheck={false}
            onChange={(ev) => setEmail(ev.target.value)}
          />
        </div>
      )}
      <PasswordField
        label={t('login.password')}
        value={password}
        onChange={setPassword}
        autoComplete="current-password"
        autoFocus={!askEmail}
      />
      <ErrorLine>{problem ? t(problem) : null}</ErrorLine>
      {retryAfter ? <p className="hint">{t('devices.password.wait', { n: retryAfter })}</p> : null}
      <div className="submit-row">
        <button type="submit" className="primary" disabled={busy || !password || (askEmail && !email.includes('@'))}>
          {t('devices.password.continue')}
        </button>
        <button type="button" className="secondary" onClick={onCancel}>
          {t('login.cancel')}
        </button>
      </div>
    </form>
  );
}

/** The Devices screen: the state of the device service and the read-only list. */
export function DevicesPanel({ onClose }: { onClose: () => void }) {
  useLang();
  const [state, setState] = useState<DevicesState | null>(null);
  const [rows, setRows] = useState<Rows>({ kind: 'loading' });
  useEffect(() => {
    let alive = true;
    let stop: (() => void) | undefined;
    onDevicesChanged((next) => alive && setState(next))
      .then((unlisten) => (alive ? (stop = unlisten) : unlisten()))
      .catch(() => undefined);
    identity
      .devicesState()
      .then((current) => alive && current && setState(current))
      .catch(() => undefined);
    return () => {
      alive = false;
      stop?.();
    };
  }, []);

  // While the shell signs the service in there is nothing to ask and nothing to list yet. A box
  // the person already sent stays: it is the one that says how that attempt went.
  const [sent, setSent] = useState(false);
  const signingIn = state?.signingIn === true;
  const ready = state?.state === 'ready' && state.signedIn && !signingIn;
  const needsPassword = state?.state === 'ready' && !state.signedIn && (!signingIn || sent);
  useEffect(() => {
    if (!ready) return;
    let alive = true;
    setRows({ kind: 'loading' });
    identity
      .devicesList()
      .then((list) => alive && setRows({ kind: 'rows', rows: list.devices }))
      .catch((code) =>
        alive &&
        // An account without a location (home) has nothing to list: the empty state, not an error.
        setRows(String(code) === 'no_location' ? { kind: 'rows', rows: [] } : { kind: 'error', code: String(code) }),
      );
    return () => {
      alive = false;
    };
  }, [ready, state?.thingeduState]);

  // A list that could not be read because nobody is signed in to the service reads as "sign in again".
  const key: Key =
    rows.kind === 'error' && rows.code === 'not_signed_in' ? 'devices.status.relogin' : statusKey(state);
  return (
    <Dialog title={t('devices.title')} onClose={onClose}>
      {(!needsPassword || signingIn) && <p role="status">{t(key)}</p>}
      {needsPassword && (
        <PasswordBox onCancel={onClose} onSubmit={() => setSent(true)} retryAfter={state?.retryAfterSec} />
      )}
      {ready && rows.kind === 'rows' && rows.rows.length === 0 && (
        <div>
          <p>
            <strong>{t('devices.empty.title')}</strong>
          </p>
          <p className="hint">{t('devices.empty.hint')}</p>
        </div>
      )}
      {ready && rows.kind === 'rows' && rows.rows.length > 0 && (
        <ul className="device-list">
          {rows.rows.map((device) => (
            <li key={device.id}>
              <span className="device-name">{device.name}</span>
              {device.room && <span className="hint"> · {device.room}</span>}
              <span className="device-power"> {t(POWER[device.power])}</span>
            </li>
          ))}
        </ul>
      )}
      {!needsPassword && (
        <div className="submit-row">
          <button type="button" className="secondary" autoFocus onClick={onClose}>
            {t('common.close')}
          </button>
        </div>
      )}
    </Dialog>
  );
}

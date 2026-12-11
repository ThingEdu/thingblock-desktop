import { useEffect, useState } from 'react';

import { Dialog } from './account/Dialog';
import { identity, onDevicesChanged, type DeviceRow, type DevicesState } from './account/identity';
import { t, useLang, type Key } from './i18n';

/** The one line the Devices screen shows about the service (copy table `devices.status.*`). */
export function statusKey(state: DevicesState | null): Key {
  if (!state || state.state === 'starting') return 'devices.status.connecting';
  if (state.state === 'mismatch') return 'devices.status.mismatch';
  if (state.state !== 'ready') return 'devices.status.down';
  if (state.thingeduState === 'error' || !state.signedIn) return 'devices.status.relogin';
  return 'devices.status.ok';
}

type Rows = { kind: 'loading' } | { kind: 'rows'; rows: DeviceRow[] } | { kind: 'error'; code: string };

const POWER: Record<DeviceRow['power'], Key> = {
  on: 'devices.state.on',
  off: 'devices.state.off',
  unknown: 'devices.state.unknown',
};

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

  const ready = state?.state === 'ready' && state.signedIn;
  useEffect(() => {
    if (!ready) return;
    let alive = true;
    setRows({ kind: 'loading' });
    identity
      .devicesList()
      .then((list) => alive && setRows({ kind: 'rows', rows: list.devices }))
      .catch((code) => alive && setRows({ kind: 'error', code: String(code) }));
    return () => {
      alive = false;
    };
  }, [ready, state?.thingeduState]);

  // A list that could not be read because nobody is signed in to the service reads as "sign in again".
  const key: Key =
    rows.kind === 'error' && rows.code === 'not_signed_in' ? 'devices.status.relogin' : statusKey(state);
  return (
    <Dialog title={t('devices.title')} onClose={onClose}>
      <p role="status">{t(key)}</p>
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
      <div className="submit-row">
        <button type="button" className="secondary" autoFocus onClick={onClose}>
          {t('common.close')}
        </button>
      </div>
    </Dialog>
  );
}

import { useEffect, useState } from 'react';

import { Dialog } from './account/Dialog';
import { identity, onDevicesChanged, type DevicesState } from './account/identity';
import { t, useLang, type Key } from './i18n';

/** The one line the Devices screen shows about the service (copy table `devices.status.*`). */
export function statusKey(state: DevicesState | null): Key {
  if (!state || state.state === 'starting') return 'devices.status.connecting';
  if (state.state === 'mismatch') return 'devices.status.mismatch';
  if (state.state !== 'ready') return 'devices.status.down';
  if (state.thingeduState === 'error' || !state.signedIn) return 'devices.status.relogin';
  return 'devices.status.ok';
}

/** The Devices screen, as far as this build goes: the state of the device service. */
export function DevicesPanel({ onClose }: { onClose: () => void }) {
  useLang();
  const [state, setState] = useState<DevicesState | null>(null);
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
  return (
    <Dialog title={t('devices.title')} onClose={onClose}>
      <p role="status">{t(statusKey(state))}</p>
      <div className="submit-row">
        <button type="button" className="secondary" autoFocus onClick={onClose}>
          {t('common.close')}
        </button>
      </div>
    </Dialog>
  );
}

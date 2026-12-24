import { useEffect, useState } from 'react';

import { identity, onDevicesChanged, type DeviceRow, type DevicesState } from './account/identity';
import { t, useLang, type Key } from './i18n';
import {
  Columns,
  Dialog,
  EmptyState,
  IconButton,
  ListCard,
  NavBar,
  PasswordField,
  Row,
  ScreenBody,
  SectionHeader,
  SkeletonList,
  StatusDot,
  TextField,
  useEscape,
  type IconName,
} from './ui';

type Rows = { kind: 'loading' } | { kind: 'rows'; rows: DeviceRow[] } | { kind: 'error'; code: string };

const ICONS: Record<string, IconName> = { light: 'bulb', switch: 'swt', plug: 'plug' };

/** Rooms in the order they first appear; devices without one come last. */
export function byRoom(rows: DeviceRow[]): { room: string | null; devices: DeviceRow[] }[] {
  const rooms = new Map<string | null, DeviceRow[]>();
  for (const device of rows) {
    const room = device.room?.trim() || null;
    rooms.set(room, [...(rooms.get(room) ?? []), device]);
  }
  return Array.from(rooms, ([room, devices]) => ({ room, devices })).sort(
    (a, b) => Number(a.room === null) - Number(b.room === null),
  );
}

/** An unknown state says nothing: sensors and hubs always are, and it would look like a fault. */
function power(device: DeviceRow) {
  if (device.power === 'unknown') return undefined;
  const on = device.power === 'on';
  return <StatusDot tone={on ? 'ok' : 'off'}>{t(on ? 'devices.state.on' : 'devices.state.off')}</StatusDot>;
}

/**
 * The shell is signed in but the device service has no account of its own (keys added later, the
 * service restarted, a restored session): the adult types the password once, here. It goes to the
 * service with the shell account's e-mail and is wiped; the shell's own session is never touched.
 */
function PasswordBox({
  signingIn,
  onCancel,
  onSubmit,
  retryAfter,
}: {
  signingIn: boolean;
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
  const incomplete = busy || !password || (askEmail && !email.includes('@'));

  const submit = async () => {
    if (incomplete) return;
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
    <Dialog
      title={t('devices.password.title')}
      onClose={onCancel}
      actions={[
        { label: t('login.cancel'), onPress: onCancel },
        { label: t('devices.password.continue'), onPress: () => void submit(), disabled: incomplete },
      ]}
    >
      <form
        className="te-form"
        noValidate
        onSubmit={(e) => {
          e.preventDefault();
          void submit();
        }}
      >
        {askEmail && (
          <TextField
            label={t('devices.password.email')}
            type="email"
            value={email}
            autoComplete="username"
            onChange={setEmail}
          />
        )}
        <PasswordField
          label={t('login.password')}
          value={password}
          onChange={setPassword}
          autoComplete="current-password"
          showLabel={t('login.show')}
          hideLabel={t('login.hide')}
          error={problem ? t(problem) : undefined}
        />
        {signingIn && (
          <p className="te-note" role="status">
            {t('devices.status.linking')}
          </p>
        )}
        {retryAfter ? <p className="te-note">{t('devices.password.wait', { n: retryAfter })}</p> : null}
        {/* Enter in a box means "Tiếp tục". */}
        <button type="submit" hidden />
      </form>
    </Dialog>
  );
}

/** The Devices screen: the read-only list of the devices, by room. Nothing here switches one. */
export function DevicesScreen({ onBack }: { onBack: () => void }) {
  useLang();
  const [state, setState] = useState<DevicesState | null>(null);
  const [rows, setRows] = useState<Rows>({ kind: 'loading' });
  // Grows with every "Làm mới" / "Thử lại": the state and the list are read again.
  const [round, setRound] = useState(0);
  useEscape(onBack);
  useEffect(() => {
    let alive = true;
    let stop: (() => void) | undefined;
    onDevicesChanged((next) => alive && setState(next))
      .then((unlisten) => (alive ? (stop = unlisten) : unlisten()))
      .catch(() => undefined);
    return () => {
      alive = false;
      stop?.();
    };
  }, []);
  useEffect(() => {
    let alive = true;
    identity
      .devicesState()
      .then((current) => alive && current && setState(current))
      .catch(() => undefined);
    return () => {
      alive = false;
    };
  }, [round]);

  // While the shell signs the service in there is nothing to ask and nothing to list yet. A box
  // the person already sent stays: it is the one that says how that attempt went.
  const [sent, setSent] = useState(false);
  const signingIn = state?.signingIn === true;
  const ready = state?.state === 'ready' && state.signedIn && !signingIn;
  const needsPassword = state?.state === 'ready' && !state.signedIn && (!signingIn || sent);
  const down = state !== null && state.state !== 'ready' && state.state !== 'starting';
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
  }, [ready, state?.thingeduState, round]);

  const failed = down || (ready && rows.kind === 'error');
  const listed = ready && rows.kind === 'rows' ? rows.rows : null;
  const again = () => {
    setRows({ kind: 'loading' });
    setRound((n) => n + 1);
  };

  let body;
  if (needsPassword) {
    body = <ScreenBody>{null}</ScreenBody>;
  } else if (failed) {
    body = (
      <EmptyState icon="alert" error title={t('devices.error.title')} actionLabel={t('devices.retry')} onAction={again} />
    );
  } else if (!listed) {
    body = (
      <ScreenBody busy>
        {signingIn && (
          <p className="te-note te-linking" role="status">
            {t('devices.status.linking')}
          </p>
        )}
        <Columns>
          <SkeletonList widths={[62, 38, 44, 55]} />
          <SkeletonList widths={[46, 58, 40]} />
        </Columns>
      </ScreenBody>
    );
  } else if (listed.length === 0) {
    body = <EmptyState icon="devices" title={t('devices.empty.title')} hint={t('devices.empty.hint')} />;
  } else {
    body = (
      <ScreenBody>
        <Columns>
          {byRoom(listed).map(({ room, devices }) => (
            <section key={room ?? ''} aria-label={room ?? t('devices.room.none')}>
              <SectionHeader>{room ?? t('devices.room.none')}</SectionHeader>
              <ListCard>
                {devices.map((device) => (
                  <Row
                    key={device.id}
                    icon={ICONS[device.kind] ?? 'hub'}
                    title={device.name}
                    subtitle={power(device)}
                  />
                ))}
              </ListCard>
            </section>
          ))}
        </Columns>
      </ScreenBody>
    );
  }

  return (
    <>
      <NavBar backLabel={t('common.back')} onBack={onBack} title={t('devices.title')}>
        {listed && listed.length > 0 && <IconButton label={t('devices.refresh')} icon="refresh" onPress={again} />}
      </NavBar>
      {body}
      {needsPassword && (
        <PasswordBox
          signingIn={signingIn}
          onCancel={onBack}
          onSubmit={() => setSent(true)}
          retryAfter={state?.retryAfterSec}
        />
      )}
    </>
  );
}

import { useCallback, useEffect, useRef, useState } from 'react';

import { AddDevice } from './addDevice';
import { DevicePanel } from './devicePanel';
import { EditBox, type Ask } from './deviceEdit';
import { identity, type DeviceRow, type LocationRow, type Power } from './account/identity';
import { t, useLang, type Key } from './i18n';
import {
  Button,
  ChipGroup,
  Dialog,
  Icon,
  IconBox,
  Menu,
  PasswordField,
  Switch,
  TextField,
  useEscape,
  usePress,
  type IconName,
  type Tone,
} from './ui';
import { sendKey, shownPower, type ClassDevices, type Places, type Send } from './useClassDevices';

/** Icon, tint and name of a kind; a kind this build does not know is "other". */
export const KINDS: Record<string, { icon: IconName; tone: Tone; name: Key }> = {
  light: { icon: 'bulb', tone: 'orange', name: 'devices.kind.light' },
  switch: { icon: 'plug', tone: 'teal', name: 'devices.kind.switch' },
  plug: { icon: 'plug', tone: 'teal', name: 'devices.kind.plug' },
  fan: { icon: 'hub', tone: 'blue', name: 'devices.kind.fan' },
  button: { icon: 'hub', tone: 'blue', name: 'devices.kind.button' },
  sensor: { icon: 'hub', tone: 'blue', name: 'devices.kind.sensor' },
  gateway: { icon: 'hub', tone: 'purple', name: 'devices.kind.gateway' },
};
export const OTHER = { icon: 'hub' as IconName, tone: 'blue' as Tone, name: 'devices.kind.other' as Key };

const GROUPS: { title: Key; has: (kind: string) => boolean }[] = [
  { title: 'devices.group.switches', has: (kind) => kind === 'switch' || kind === 'plug' },
  { title: 'devices.group.lights', has: (kind) => kind === 'light' },
  { title: 'devices.group.other', has: (kind) => !['switch', 'plug', 'light', 'gateway'].includes(kind) },
  { title: 'devices.group.gateway', has: (kind) => kind === 'gateway' },
];

/** A list with nothing in it and no open location: the location could not be opened. */
export const notOpen = (rows: DeviceRow[], places: Places) => rows.length === 0 && !places.location;

/** Is there another location to go to? A service that cannot list them offers none. */
export const canChoose = ({ location, locations }: Places) => locations.length > (location ? 1 : 0);

/**
 * Beside the screen's title, the one place for the location: the one being looked at and, when
 * there are others, every one of them with how much is in it.
 */
function LocationPicker({ places, onChoose }: { places: Places; onChoose: (to: LocationRow) => void }) {
  const { location } = places;
  const choosable = canChoose(places);
  if (!location && !choosable) return null;
  const label = location ? `${t('devices.location')}: ${location}` : t('devices.location.choose');
  const inner = (
    <>
      <Icon name="home" size={16} />
      <b title={location ?? undefined}>{location ?? t('devices.location.choose')}</b>
      {choosable && location && <span>{t('devices.location.change')}</span>}
      {choosable && <Icon name="down" size={16} />}
    </>
  );
  if (!choosable) {
    return (
      <button type="button" className="te-place" aria-label={label} disabled>
        {inner}
      </button>
    );
  }
  return (
    <Menu
      className="te-place"
      trigger={inner}
      label={label}
      heading={t('devices.location.choose')}
      align="start"
      disabled={places.switching}
      value={places.locationId ?? ''}
      options={places.locations.map(({ id, name, deviceCount }) => ({
        value: id,
        label: name,
        detail:
          typeof deviceCount === 'number'
            ? t(deviceCount === 1 ? 'devices.countOne' : 'devices.count', { n: deviceCount })
            : undefined,
      }))}
      onSelect={(id) => {
        const to = places.locations.find((l) => l.id === id);
        if (to) onChoose(to);
      }}
    />
  );
}

export function AddButton({ onPress }: { onPress: () => void }) {
  return (
    <button type="button" className="te-add" onClick={onPress}>
      <Icon name="add" size={18} />
      {t('add.button')}
    </button>
  );
}

/**
 * Nothing to show in this list: not opened, empty here with devices (or an unknown number of them)
 * elsewhere, or really empty.
 */
function NoDevices({
  places,
  onRetry,
  onChoose,
  onAdd,
}: {
  places: Places;
  onAdd: () => void;
  onRetry: () => void;
  onChoose: (to: LocationRow) => void;
}) {
  if (places.none) {
    return (
      <div className="te-empty">
        <span className="te-empty-icon">
          <Icon name="home" size={30} />
        </span>
        <h2>{t('devices.location.none')}</h2>
        <p className="te-note">{t('devices.location.none.hint')}</p>
        <Button onPress={onRetry}>{t('devices.retry')}</Button>
      </div>
    );
  }
  if (!places.location) {
    return (
      <div className="te-empty te-empty-warn">
        <span className="te-empty-icon">
          <Icon name="hub" size={30} />
        </span>
        <h2>{t('devices.location.notOpen')}</h2>
        {/* With locations to choose from, the button beside the title is the way on. */}
        {!canChoose(places) && <Button onPress={onRetry}>{t('devices.retry')}</Button>}
      </div>
    );
  }
  // The one with the most devices; failing that, one whose number the service does not know.
  const count = (l: LocationRow) => l.deviceCount ?? 0;
  const other = places.locations
    .filter((l) => l.id !== places.locationId && l.deviceCount !== 0)
    .sort((a, b) => count(b) - count(a))[0];
  if (!other) {
    return (
      <div className="te-empty">
        <span className="te-empty-icon">
          <Icon name="devices" size={30} />
        </span>
        <h2>{t('devices.empty.title')}</h2>
        <AddButton onPress={onAdd} />
      </div>
    );
  }
  const known = count(other) > 0;
  const heading = known
    ? t(count(other) === 1 ? 'devices.location.elsewhereOne' : 'devices.location.elsewhere', {
        name: other.name,
        n: count(other),
      })
    : t('devices.empty.title');
  return (
    <div className="te-empty">
      <span className="te-empty-icon">
        <Icon name="devices" size={30} />
      </span>
      <h2>{heading}</h2>
      <Button onPress={() => onChoose(other)}>
        {t(known ? 'devices.location.go' : 'devices.location.look', { name: other.name })}
      </Button>
    </div>
  );
}

export const roomOf = (device: DeviceRow) => device.room?.trim() || null;

/** The SDK says offline, or the device did not answer when asked. Unknown is neither. */
export const isOffline = (device: DeviceRow) => device.online === false || device.reachable === false;

/** What is counted: only what is confirmed. An offline device is neither on nor off. */
export function powerOf(device: DeviceRow): Power {
  if (isOffline(device)) return 'unknown';
  const channels = device.channels ?? [];
  if (!channels.some((c) => c.confirmed === false)) return device.power;
  return channels.some((c) => c.power === 'on' && c.confirmed !== false) ? 'on' : 'unknown';
}

/** The groups of the devices, in the order they first appear. */
export function roomsOf(rows: DeviceRow[]): string[] {
  return Array.from(new Set(rows.map(roomOf).filter((room): room is string => room !== null)));
}

/** A status line under a name: how the last press went, else what the service says. */
export function Status({
  power,
  send,
  offline,
  asking,
  unconfirmed,
  onRetry,
}: {
  /** Taken as done without the device saying so. */
  unconfirmed?: boolean;
  power: Power;
  send?: Send;
  offline?: boolean;
  /** The service is still asking the device. */
  asking?: boolean;
  onRetry: (on: boolean) => void;
}) {
  if (offline) {
    return (
      <span className="te-dev-status te-dev-status-bad">
        <i className="te-dot te-dot-bad" aria-hidden="true" />
        {t('devices.state.offline')}
      </span>
    );
  }
  if (send?.status === 'sending') {
    return (
      <span className="te-dev-status" role="status">
        <span className="te-spin" aria-hidden="true" />
        {t('devices.state.sending')}
      </span>
    );
  }
  if (send?.status === 'unconfirmed') {
    return (
      <span className="te-dev-status" role="status">
        <i className="te-dot te-dot-off" aria-hidden="true" />
        {t('devices.state.notConfirmed')}
      </span>
    );
  }
  if (send?.status === 'failed') {
    return (
      <span className="te-dev-status te-dev-status-bad" role="status">
        {t('devices.state.noAnswer')}
        <button type="button" className="te-link te-dev-retry" onClick={() => onRetry(send.on)}>
          {t('devices.send.retry')}
        </button>
      </span>
    );
  }
  if (asking && power === 'unknown') {
    return (
      <span className="te-dev-status" role="status">
        <span className="te-spin" aria-hidden="true" />
        {t('devices.state.asking')}
      </span>
    );
  }
  return (
    <span className="te-dev-status">
      <i className={`te-dot te-dot-${power === 'on' ? 'ok' : 'off'}`} aria-hidden="true" />
      {t(power === 'on' ? 'devices.state.on' : power === 'off' ? 'devices.state.off' : 'devices.state.unknown')}
      {unconfirmed && power !== 'unknown' && <em className="te-dev-unconfirmed">{t('devices.state.unconfirmed')}</em>}
    </span>
  );
}

/** Never locked by a press: it moves at once, and the next press replaces the one before. */
export function PowerSwitch({
  label,
  power,
  confirmed,
  send,
  offline,
  onPress,
}: {
  label: string;
  power: Power;
  confirmed?: boolean | null;
  send?: Send;
  offline: boolean;
  onPress: (on: boolean) => void;
}) {
  const shown = shownPower(power, confirmed, send);
  // Offline: whatever was last heard of it is not shown as its state.
  const checked = !offline && shown === 'on';
  return (
    <Switch
      label={label}
      checked={checked}
      unknown={!offline && shown === 'unknown'}
      disabled={offline}
      onToggle={() => onPress(!checked)}
    />
  );
}

/** Open ThingBlock with this device already chosen in its blocks. */
function ProgramLink({ name, onPress }: { name: string; onPress: () => Promise<void> }) {
  const { pending, press } = usePress(onPress);
  return (
    <button
      type="button"
      className="te-link te-dev-program"
      aria-label={t('devices.program.label', { name })}
      disabled={pending}
      onClick={press}
    >
      <Icon name="blocks" size={14} />
      {t('devices.program')}
    </button>
  );
}

/** What a card can be asked to do besides switching. */
interface CardActions {
  canRename: boolean;
  onOpen: (id: string) => void;
  onAsk: (ask: Ask) => void;
  onProgram?: (id: string) => Promise<void>;
}

type Act = 'rename' | 'room' | 'program' | 'delete';

function DeviceCard({
  device,
  sends,
  onSend,
  onOpen,
  onAsk,
  onProgram,
  fresh,
  canRename,
}: { device: DeviceRow; fresh: boolean } & CardActions &
  Pick<ClassDevices, 'sends'> & {
    onSend: ClassDevices['send'];
  }) {
  const kind = KINDS[device.kind] ?? OTHER;
  const channels = device.channels ?? [];
  // Sensors and buttons have no power: no switch, and no state the service could give. The
  // central controller is never switched from here.
  const switchable = device.kind !== 'gateway' && (device.capabilities ?? []).includes('power');
  const many = switchable && channels.length >= 2;
  // Only what the service says: unknown is not offline.
  const offline = isOffline(device);
  const asking = device.pending === true && device.reported === false;
  const only = channels.length === 1 ? channels[0].element : null;
  const onlySend = sends[sendKey(device.id, only)];
  const press = (element: number | null) => (on: boolean) => void onSend(device.id, element, on);
  return (
    <article className={`te-card te-dev${many ? ' te-dev-multi' : ''}${fresh ? ' te-dev-new' : ''}`} aria-label={device.name}>
      <div className="te-dev-head">
        {/* For the mouse; the keyboard and the screen reader have the name. */}
        <button type="button" className="te-dev-icon" tabIndex={-1} aria-hidden="true" onClick={() => onOpen(device.id)}>
          <IconBox icon={kind.icon} tone={kind.tone} />
        </button>
        <span className="te-dev-name">
          <button
            type="button"
            className="te-dev-open"
            aria-label={t('devices.detail', { name: device.name })}
            onClick={() => onOpen(device.id)}
          >
            <b title={device.name}>{device.name}</b>
          </button>
          {(offline || (switchable && !many)) && (
            <Status
              power={device.power}
              send={onlySend}
              offline={offline}
              asking={asking}
              unconfirmed={channels[0]?.confirmed === false}
              onRetry={press(only)}
            />
          )}
        </span>
        {switchable && !many && (
          <PowerSwitch
            label={device.name}
            power={device.power}
            confirmed={channels[0]?.confirmed}
            send={onlySend}
            offline={offline}
            onPress={press(only)}
          />
        )}
        <Menu<Act>
          icon="more"
          label={t('devices.options', { name: device.name })}
          options={[
            ...(canRename ? [{ value: 'rename' as const, icon: 'edit' as const, label: t('devices.rename') }] : []),
            { value: 'room', icon: 'devices', label: t('devices.room.change') },
            ...(switchable && onProgram
              ? [{ value: 'program' as const, icon: 'blocks' as const, label: t('devices.program') }]
              : []),
            {
              value: 'delete',
              icon: 'trash',
              label: t('devices.delete'),
              bad: true,
              divided: true,
              disabled: device.kind === 'gateway',
              note: device.kind === 'gateway' ? t('devices.delete.hub') : undefined,
            },
          ]}
          onSelect={(act) => {
            if (act === 'program') void onProgram?.(device.id);
            else onAsk({ kind: act, id: device.id });
          }}
        />
      </div>
      {many && (
        <ul className="te-dev-channels">
          {channels.map((channel) => {
            const send = sends[sendKey(device.id, channel.element)];
            const label = channel.label || String(channel.element);
            return (
              <li key={channel.element}>
                <span className="te-dev-name">
                  <span>{label}</span>
                  {!offline && (
                    <Status
                      power={channel.power}
                      send={send}
                      asking={asking}
                      unconfirmed={channel.confirmed === false}
                      onRetry={press(channel.element)}
                    />
                  )}
                </span>
                <PowerSwitch
                  label={`${device.name} · ${label}`}
                  power={channel.power}
                  confirmed={channel.confirmed}
                  send={send}
                  offline={offline}
                  onPress={press(channel.element)}
                />
              </li>
            );
          })}
        </ul>
      )}
      {offline && switchable && <p className="te-dev-why">{t('devices.offline.hint')}</p>}
      <footer className="te-dev-foot">
        <span>
          {roomOf(device) ?? t('devices.room.none')}
          {' · '}
          {t(kind.name)}
        </span>
        {switchable && onProgram && <ProgramLink name={device.name} onPress={() => onProgram(device.id)} />}
      </footer>
    </article>
  );
}

/** `''` is all, `-` the ungrouped, `r:<name>` one group. */
function DeviceGrid({
  rows,
  devices,
  fresh,
  ...actions
}: { rows: DeviceRow[]; devices: ClassDevices; fresh: string | null } & CardActions) {
  const [chosen, setChosen] = useState('');
  const rooms = roomsOf(rows);
  const options = [
    { value: '', label: t('devices.filter.all') },
    ...rooms.map((room) => ({ value: `r:${room}`, label: room })),
    { value: '-', label: t('devices.room.none') },
  ];
  // A group that has gone falls back to all.
  const filter = options.some((o) => o.value === chosen) ? chosen : '';
  const visible = rows.filter((d) => !filter || (filter === '-' ? roomOf(d) === null : `r:${roomOf(d)}` === filter));
  return (
    <>
      {rooms.length > 0 && (
        <ChipGroup label={t('devices.overview.groups')} options={options} value={filter} onChange={setChosen} />
      )}
      {visible.length === 0 && <p className="te-devices-nomatch">{t('devices.filter.none')}</p>}
      {GROUPS.map(({ title, has }) => {
        const group = visible.filter((d) => has(d.kind));
        if (group.length === 0) return null;
        return (
          <section key={title} className="te-devices-group" aria-label={t(title)}>
            <header>
              <h2>{t(title)}</h2>
              <span>{t(group.length === 1 ? 'devices.countOne' : 'devices.count', { n: group.length })}</span>
            </header>
            <div className="te-devices-grid">
              {group.map((device) => (
                <DeviceCard
                  key={device.id}
                  device={device}
                  sends={devices.sends}
                  onSend={devices.send}
                  fresh={device.id === fresh}
                  {...actions}
                />
              ))}
            </div>
          </section>
        );
      })}
    </>
  );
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

/** The Devices screen: the class devices by kind, each switched from its card. */
export function DevicesScreen({
  devices,
  onBack,
  onProgram,
  onChoose,
  onToast,
  adding,
  onAdding,
  canRename,
}: {
  canRename: boolean;
  adding: boolean;
  onAdding: (open: boolean) => void;
  devices: ClassDevices;
  onBack: () => void;
  onProgram?: (id: string) => Promise<void>;
  onChoose: (to: LocationRow) => void;
  onToast: (text: string) => void;
}) {
  useLang();
  const { state, listing } = devices;
  const rows = listing.kind === 'rows' ? listing.rows : null;
  const [openId, setOpenId] = useState<string | null>(null);
  const [asked, setAsked] = useState<Ask | null>(null);
  // The panel and the boxes keep the device they were opened for while a read no longer has it.
  const seen = useRef(new Map<string, DeviceRow>());
  rows?.forEach((d) => seen.current.set(d.id, d));
  const open = openId === null || !rows ? undefined : seen.current.get(openId);
  /** The device just added, framed in the list. */
  const [fresh, setFresh] = useState<string | null>(null);
  // Nothing of one session is left on screen for the next.
  useEffect(() => {
    if (rows) return;
    seen.current.clear();
    setOpenId(null);
    setAsked(null);
  }, [rows]);
  // The location the box was opened in; a switch by the service is said inside it, not by closing.
  const place = useRef('');
  if (!adding) place.current = devices.places.location ?? '';
  const closeAdd = useCallback(() => onAdding(false), [onAdding]);
  useEscape(open ? () => setOpenId(null) : onBack);
  // While the shell signs the service in there is nothing to ask and nothing to list yet. A box
  // the person already sent stays: it is the one that says how that attempt went.
  const [sent, setSent] = useState(false);
  const signingIn = state?.signingIn === true;
  const needsPassword = state?.state === 'ready' && !state.signedIn && (!signingIn || sent);

  let body;
  if (needsPassword) {
    body = null;
  } else if (listing.kind === 'error') {
    body = (
      <div className="te-empty te-empty-warn">
        <span className="te-empty-icon">
          <span aria-hidden="true">
            <IconBox icon="hub" tone="orange" />
          </span>
        </span>
        <h2 role="alert">{t('devices.error.title')}</h2>
        <Button onPress={devices.refresh}>{t('devices.retry')}</Button>
      </div>
    );
  } else if (listing.kind === 'loading') {
    body = (
      <p className="te-devices-wait" role="status">
        {t(signingIn ? 'devices.status.linking' : 'devices.loading')}
      </p>
    );
  } else if (listing.rows.length === 0) {
    body = <NoDevices places={devices.places} onRetry={devices.refresh} onChoose={onChoose} onAdd={() => onAdding(true)} />;
  } else {
    body = (
      <DeviceGrid
        canRename={canRename}
        rows={listing.rows}
        devices={devices}
        onProgram={onProgram}
        onOpen={setOpenId}
        onAsk={setAsked}
        fresh={fresh}
      />
    );
  }

  return (
    <>
    <div
      className="te-content te-devices"
      aria-busy={(listing.kind === 'loading' && !needsPassword) || undefined}
      // While the panel is open the list is seen, not pressed.
      {...(open ? { inert: '' } : {})}
    >
      <div className="te-devices-head">
        <h1>{t('band.title')}</h1>
        <LocationPicker places={devices.places} onChoose={onChoose} />
      </div>
      {body}
      {needsPassword && (
        <PasswordBox
          signingIn={signingIn}
          onCancel={onBack}
          onSubmit={() => setSent(true)}
          retryAfter={state?.retryAfterSec}
        />
      )}
    </div>
    {/* Not tied to the list: a read that fails while a device is being written must not end it.
        Signing out or leaving the screen takes the box, and so the addition, away. */}
    {adding && (
      <AddDevice location={place.current} devices={devices} onClose={closeAdd} onAdded={setFresh} />
    )}
    {open && (
      <DevicePanel
        canRename={canRename}
        device={open}
        gone={!rows?.some((d) => d.id === open.id)}
        devices={devices}
        onClose={() => setOpenId(null)}
        onAsk={setAsked}
        onProgram={onProgram}
      />
    )}
    {asked && rows && seen.current.has(asked.id) && (
      <EditBox
        key={`${asked.kind}:${asked.id}:${asked.kind === 'channel' ? asked.element : ''}`}
        ask={asked}
        device={seen.current.get(asked.id)!}
        devices={devices}
        onClose={() => setAsked(null)}
        onToast={onToast}
        unanswered={Object.entries(devices.sends).some(
          ([key, send]) =>
            (send.status === 'failed' || send.gaveUp !== undefined) && (JSON.parse(key) as [string])[0] === asked.id,
        ) || (devices.levels[asked.id] !== undefined && devices.levels[asked.id].status !== 'sending')}
        onDeleted={() => {
          seen.current.delete(asked.id);
          setOpenId((now) => (now === asked.id ? null : now));
          onToast(t('devices.delete.done'));
        }}
      />
    )}
    </>
  );
}

/** The sidebar's counts, with no visible heading: counted from the list on screen, so nothing is made up. */
export function ClassOverview({ rows }: { rows: DeviceRow[] }) {
  useLang();
  const cells: [Tone, number, Key][] = [
    ['blue', rows.length, 'devices.title'],
    ['purple', roomsOf(rows).length, 'devices.overview.groups'],
    ['teal', rows.filter((d) => powerOf(d) === 'on').length, 'devices.overview.on'],
    ['orange', rows.filter((d) => powerOf(d) === 'off').length, 'devices.overview.off'],
  ];
  return (
    <section className="te-overview" aria-label={t('band.title')}>
      <dl>
        {cells.map(([tone, n, name]) => (
          <div key={name} className={`te-metric te-metric-${tone}`}>
            <dt>{t(name)}</dt>
            <dd>{n}</dd>
          </div>
        ))}
      </dl>
    </section>
  );
}

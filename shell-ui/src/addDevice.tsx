/**
 * Adding a Bluetooth Mesh device through the controller box. The shell's service does the work and
 * reports each step (`devices://pair`); this box shows the step and asks what the service cannot.
 * Leaving the box, by any way, ends the addition.
 */
import { useCallback, useEffect, useRef, useState, type ReactNode } from 'react';

import {
  identity,
  onPair,
  type Candidate,
  type Hub,
  type PairEvent,
  type Room,
} from './account/identity';
import { t, useLang, type Key } from './i18n';
import { Dialog, Icon, TextField, type DialogAction } from './ui';
import type { ClassDevices } from './useClassDevices';

/** Where the person is before the service has a session, and after one. */
type Own =
  | { at: 'type' }
  | { at: 'guide'; back: Own }
  | { at: 'checking' }
  | { at: 'hubs'; hubs: Hub[] }
  | { at: 'noCheck' }
  /** The addition before this one has not stopped yet. */
  | { at: 'busy' }
  /** The service has the session; its events say the step. */
  | { at: 'session' };

/** Signal at least this strong reads as near. */
const NEAR = -65;
/** Several devices of a kind share a name: the end of the address tells them apart. */
const labelOf = ({ id, name, suffix }: Candidate) =>
  `${name} · ${suffix || id.replace(/[^0-9a-z]/gi, '').slice(-4).toUpperCase()}`;
const fold = (name: string) => name.trim().toLocaleLowerCase('vi');

function Busy({ text, percent }: { text: Key; percent?: number }) {
  return (
    <div className="te-wizard-busy" role="status">
      <p>{t(text)}</p>
      <progress className="te-progress" max={100} value={percent} aria-label={t(text)} />
      {percent !== undefined && <b>{Math.round(percent)}%</b>}
    </div>
  );
}

function Warn({ title, children }: { title: Key; children?: ReactNode }) {
  return (
    <div className="te-panel-warn" role="alert">
      <b>{t(title)}</b>
      {children}
    </div>
  );
}

function Guide() {
  const steps: Key[] = ['add.guide.open', 'add.guide.signIn', 'add.guide.location', 'add.guide.press'];
  return (
    <div className="te-wizard-guide">
      <span className="te-empty-icon">
        <Icon name="hub" size={30} />
      </span>
      <h3>{t('add.guide.title')}</h3>
      <ol>
        {steps.map((key) => (
          <li key={key}>{t(key)}</li>
        ))}
      </ol>
    </div>
  );
}

export function AddDevice({
  location,
  devices,
  onClose,
  onAdded,
}: {
  location: string;
  devices: ClassDevices;
  onClose: () => void;
  onAdded: (id: string) => void;
}) {
  useLang();
  const [own, setOwn] = useState<Own>({ at: 'type' });
  const [event, setEvent] = useState<PairEvent | null>(null);
  const [hub, setHub] = useState<Hub | null>(null);
  const [picked, setPicked] = useState<string | null>(null);
  /** The question before the service is told to write the device to the controller. */
  const [confirming, setConfirming] = useState<Candidate | null>(null);
  const [chosen, setChosen] = useState<Candidate | null>(null);
  const [sent, setSent] = useState(false);
  const [problem, setProblem] = useState<string | null>(null);
  const [leaving, setLeaving] = useState(false);
  const [name, setName] = useState('');
  const [nameProblem, setNameProblem] = useState<Key | null>(null);
  const [rooms, setRooms] = useState<Room[]>([]);
  const [room, setRoom] = useState('');

  // Is there something in the shell to end? Read by the clean-up, so kept outside the state.
  const running = useRef(false);
  // Grows with every restart and on leaving: late answers of the one before are dropped.
  const round = useRef(0);
  const listening = useRef<Promise<unknown>>();

  const cancel = useCallback(() => {
    round.current += 1;
    if (!running.current) return Promise.resolve();
    running.current = false;
    return identity.devicesPairCancel().catch(() => undefined);
  }, []);

  useEffect(() => {
    let alive = true;
    let stop: (() => void) | undefined;
    listening.current = onPair((next) => {
      if (!alive) return;
      if (next.step === 'done' || next.step === 'failed' || next.step === 'cancelled') running.current = false;
      setEvent(next);
    })
      .then((unlisten) => (alive ? (stop = unlisten) : unlisten()))
      .catch(() => undefined);
    return () => {
      alive = false;
      stop?.();
      void cancel();
    };
  }, [cancel]);

  const step = own.at === 'session' ? (event?.step ?? 'loading') : null;
  const session = event?.session;
  const written = sent || event?.mayHaveChanged === true;
  const over = step === 'done' || step === 'failed' || step === 'cancelled';

  const reload = devices.reload;
  useEffect(() => {
    if (over) void reload();
    if (over) setLeaving(false);
    if (step === 'done' && event?.deviceId) onAdded(event.deviceId);
  }, [over, step, event?.deviceId, onAdded, reload]);

  useEffect(() => {
    if (step !== 'naming') return;
    setName(chosen?.name ?? '');
    let alive = true;
    identity
      .devicesRooms()
      .then((list) => alive && setRooms(list ?? []))
      .catch(() => undefined);
    return () => {
      alive = false;
    };
  }, [step === 'naming']); // eslint-disable-line react-hooks/exhaustive-deps

  const lookForHubs = async () => {
    await cancel();
    const mine = ++round.current;
    setEvent(null);
    setSent(false);
    setProblem(null);
    setConfirming(null);
    setOwn({ at: 'checking' });
    try {
      const hubs = await identity.devicesPairHubs();
      if (mine !== round.current) return;
      setHub((now) => hubs.find((h) => h.id === now?.id) ?? hubs[0] ?? null);
      setOwn({ at: 'hubs', hubs });
    } catch (code) {
      if (mine === round.current) setOwn({ at: String(code) === 'pairing_busy' ? 'busy' : 'noCheck' });
    }
  };

  const start = async () => {
    if (!hub) return;
    const mine = ++round.current;
    setEvent(null);
    setPicked(null);
    setOwn({ at: 'session' });
    await listening.current;
    if (mine !== round.current) return;
    running.current = true;
    try {
      await identity.devicesPairStart(hub.id);
    } catch (code) {
      if (mine !== round.current) return;
      running.current = false;
      setProblem(String(code));
    }
  };

  /** One command of the session; what it does comes back as events. */
  const tell = (command: () => Promise<void>) => {
    const mine = round.current;
    setProblem(null);
    command().catch((code) => mine === round.current && setProblem(String(code)));
  };

  // A refused command ends the attempt, except at the naming step: the device is on the controller
  // by then, so the box stays and the name can be sent again.
  const refused = problem !== null && step !== 'naming';

  // While it writes, and once it has written, there is nothing to cancel, only to leave.
  const writing = step === 'commissioning' || step === 'syncing';
  const done = writing || step === 'naming';
  const close = () => {
    // Stopping now cannot take back what may be written already: asked first.
    if (own.at === 'session' && written && !over && !refused) return setLeaving(true);
    onClose();
  };

  const finish = () => {
    const typed = name.trim();
    const rows = devices.listing.kind === 'rows' ? devices.listing.rows : [];
    if (!typed) return setNameProblem('devices.name.empty');
    if (rows.some((d) => fold(d.name) === fold(typed))) return setNameProblem('devices.name.taken');
    tell(() => identity.devicesPairFinish(session!, typed, room || null));
  };

  const cancelAction: DialogAction = { label: t('devices.cancel'), onPress: close };
  const back = (onPress: () => void): DialogAction => ({ label: t('add.back'), onPress });
  const primary = (key: Key, onPress: () => void, disabled = false): DialogAction => ({
    label: t(key),
    onPress,
    tone: 'primary',
    disabled,
  });

  let body: ReactNode;
  let actions: DialogAction[] = [cancelAction];

  if (own.at === 'type') {
    body = (
      <div className="te-wizard-types">
        <button type="button" onClick={() => void lookForHubs()}>
          <span className="te-wizard-icon">
            <Icon name="bt" size={22} />
          </span>
          <b>{t('add.mesh')}</b>
          <small>{t('add.mesh.hint')}</small>
        </button>
        <button type="button" onClick={() => setOwn({ at: 'guide', back: own })}>
          <span className="te-wizard-icon te-wizard-icon-hub">
            <Icon name="hub" size={22} />
          </span>
          <b>{t('devices.group.gateway')}</b>
          <small>{t('add.guide.short')}</small>
        </button>
      </div>
    );
  } else if (own.at === 'guide') {
    body = <Guide />;
    actions = [back(() => setOwn(own.back)), primary('add.understood', onClose)];
  } else if (own.at === 'checking') {
    body = <Busy text="add.checking" />;
    actions = [back(() => (void cancel(), setOwn({ at: 'type' }))), cancelAction];
  } else if (own.at === 'busy' || (own.at === 'session' && problem === 'pairing_busy')) {
    body = (
      <Warn title="add.stopping">
        <span>{t('add.stopping.hint')}</span>
      </Warn>
    );
    actions = [cancelAction, primary('devices.retry', () => void lookForHubs())];
  } else if (own.at === 'noCheck' || (own.at === 'hubs' && own.hubs.length === 0)) {
    body = (
      <Warn title={own.at === 'noCheck' ? 'add.noCheck' : 'add.noHub'}>
        <span>{t(own.at === 'noCheck' ? 'devices.save.check' : 'add.noHub.hint')}</span>
        <span className="te-wizard-links">
          <button type="button" className="te-link" onClick={() => void lookForHubs()}>
            {t('devices.retry')}
          </button>
          {own.at === 'hubs' && (
            <button type="button" className="te-link" onClick={() => setOwn({ at: 'guide', back: own })}>
              {t('add.how')}
            </button>
          )}
        </span>
      </Warn>
    );
    actions = [back(() => setOwn({ at: 'type' })), cancelAction];
  } else if (own.at === 'hubs') {
    body = (
      <>
        <h3>{t('add.chooseHub')}</h3>
        <div className="te-choices" role="radiogroup" aria-label={t('add.chooseHub')}>
          {own.hubs.map((h) => (
            <label key={h.id} className="te-choice">
              <input type="radio" name="te-hub" checked={hub?.id === h.id} onChange={() => setHub(h)} />
              <span>{h.name}</span>
            </label>
          ))}
        </div>
      </>
    );
    actions = [
      back(() => setOwn({ at: 'type' })),
      { label: t('add.checkAgain'), onPress: () => void lookForHubs() },
      cancelAction,
      primary('add.search', () => void start(), !hub),
    ];
  } else if (refused || step === 'failed' || step === 'cancelled') {
    body = (
      <Warn title="add.failed">
        {written && <span>{t('add.failed.partly')}</span>}
      </Warn>
    );
    actions = [cancelAction, primary('devices.retry', () => void lookForHubs())];
  } else if (confirming) {
    body = (
      <>
        <h3>{t('add.confirm', { name: labelOf(confirming), hub: hub?.name ?? '' })}</h3>
        <p className="te-note">{t('add.confirm.hint')}</p>
      </>
    );
    actions = [
      back(() => setConfirming(null)),
      cancelAction,
      primary('add.pairNow', () => {
        setSent(true);
        setChosen(confirming);
        setConfirming(null);
        // Until the next event the box already shows the work, not the list again.
        setEvent((now) => now && { ...now, step: 'identifying' });
        tell(() => identity.devicesPairSelect(session!, confirming.id));
      }),
    ];
  } else if (step === 'choose') {
    const found = event?.candidates ?? [];
    const selected = found.find((c) => c.id === picked) ?? found[0];
    const toHubs = back(() => void lookForHubs());
    const again: DialogAction = { label: t('add.searchAgain'), onPress: () => tell(() => identity.devicesPairScan(session!)) };
    if (!selected) {
      body = (
        <Warn title="add.none">
          <span>{t('add.none.hint')}</span>
          <span>{t('add.none.bluetooth')}</span>
        </Warn>
      );
      actions = [toHubs, cancelAction, { ...again, tone: 'primary' }];
    } else {
      body = (
        <>
          <h3>{t('add.choose')}</h3>
          <div className="te-choices" role="radiogroup" aria-label={t('add.choose')}>
            {found.map((c) => (
              <label key={c.id} className="te-choice">
                <input type="radio" name="te-candidate" checked={selected.id === c.id} onChange={() => setPicked(c.id)} />
                <span>
                  {labelOf(c)}
                  <small>{t(c.rssi >= NEAR ? 'add.near' : 'add.far')}</small>
                </span>
              </label>
            ))}
          </div>
        </>
      );
      actions = [toHubs, again, cancelAction, primary('add.add', () => setConfirming(selected))];
    }
  } else if (step === 'naming') {
    body = (
      <form
        className="te-form"
        noValidate
        onSubmit={(e) => {
          e.preventDefault();
          finish();
        }}
      >
        <TextField
          label={t('devices.name')}
          value={name}
          maxLength={64}
          autoComplete="off"
          onChange={(next) => {
            setName(next);
            setNameProblem(null);
            setProblem(null);
          }}
          error={nameProblem ? t(nameProblem) : problem === 'name_taken' ? t('devices.name.taken') : undefined}
        />
        {problem && problem !== 'name_taken' && (
          <Warn title={problem === 'no_answer' ? 'devices.save.unknown' : 'devices.save.failed'} />
        )}
        <h3>{t('devices.room.label')}</h3>
        <div className="te-chips" role="radiogroup" aria-label={t('devices.room.label')}>
          {[{ id: '', name: t('devices.room.none') }, ...rooms].map((r) => (
            <label key={r.id} className="te-chip te-chip-radio">
              <input type="radio" name="te-new-room" checked={room === r.id} onChange={() => setRoom(r.id)} />
              <span>{r.name}</span>
            </label>
          ))}
        </div>
        <button type="submit" hidden />
      </form>
    );
    actions = [cancelAction, primary('add.done', finish)];
  } else if (step === 'done') {
    body = (
      <div className="te-wizard-guide" role="status">
        <span className="te-empty-icon">
          <Icon name="check" size={30} />
        </span>
        <h3>{t('add.added')}</h3>
      </div>
    );
    actions = [primary('add.done', onClose)];
  } else {
    const found = event?.candidates.length ?? 0;
    body = (
      <>
        <Busy
          text={
            step === 'scanning'
              ? 'add.scanning'
              : step === 'identifying'
                ? 'add.identifying'
                : step === 'commissioning'
                  ? 'add.commissioning'
                  : step === 'syncing'
                    ? 'add.saving'
                    : 'add.preparing'
          }
          percent={step === 'commissioning' ? event?.percent : undefined}
        />
        {step === 'scanning' && found > 0 && (
          <p className="te-note">{t(found === 1 ? 'add.foundOne' : 'add.found', { n: found })}</p>
        )}
      </>
    );
  }

  return (
    <>
      <Dialog title={t('add.title')} onClose={close} actions={actions} spread className="te-dialog-wizard">
        <p className="te-wizard-place">
          {t('devices.location')}: {location}
        </p>
        {body}
      </Dialog>
      {leaving && (
        <Dialog
          title={t('add.stop')}
          onClose={() => setLeaving(false)}
          actions={[
            { label: t('add.stop.go'), onPress: () => setLeaving(false) },
            { label: t(done ? 'devices.close' : 'add.stop.end'), onPress: onClose, tone: 'bad' },
          ]}
        >
          <p className="te-note">{t(writing ? 'add.stop.writing' : done ? 'add.stop.written' : 'add.stop.hint')}</p>
        </Dialog>
      )}
    </>
  );
}

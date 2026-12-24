/** The boxes that change a device: its name, the name of a channel, its group; and delete it. */
import { useEffect, useRef, useState } from 'react';

import { identity, type DeviceRow, type Room } from './account/identity';
import { isOffline, roomOf } from './devices';
import { t, useLang, type Key } from './i18n';
import { Dialog, TextField, type DialogAction } from './ui';
import type { ClassDevices } from './useClassDevices';

export type Ask = { id: string } & ({ kind: 'rename' | 'room' | 'delete' } | { kind: 'channel'; element: number });

interface BoxProps {
  device: DeviceRow;
  devices: ClassDevices;
  onClose: () => void;
  onToast: (text: string) => void;
}

/**
 * One change at a time. The box can be closed while it is under way: the command runs on, and what
 * it came to is then said in a toast. Whatever the answer, the list is read again.
 */
function useChange({ devices, onClose, onToast }: BoxProps, failed: Key) {
  const [saving, setSaving] = useState(false);
  const [problem, setProblem] = useState<string | null>(null);
  const alive = useRef(true);
  const busy = useRef(false);
  useEffect(() => {
    alive.current = true;
    return () => {
      alive.current = false;
    };
  }, []);
  const run = async (change: () => Promise<void>, done?: () => void) => {
    if (busy.current) return;
    busy.current = true;
    setSaving(true);
    setProblem(null);
    try {
      await change();
      // Read again before the box goes: what is behind it is then the new list.
      await devices.reload();
      done?.();
      if (alive.current) onClose();
    } catch (error) {
      void devices.reload();
      if (alive.current) {
        setProblem(String(error));
        setSaving(false);
      } else {
        const code = String(error);
        onToast(t(code === 'server_changed' ? 'devices.save.changedMore' : code === 'no_answer' ? 'devices.save.unknown' : failed));
      }
    } finally {
      busy.current = false;
    }
  };
  return { saving, problem, setProblem, run };
}

/** "Huỷ" and "Lưu"; while saving, "Đóng" and a locked "Đang lưu…". */
const buttons = (saving: boolean, onClose: () => void, save: () => void, disabled = false): DialogAction[] => [
  { label: t(saving ? 'devices.close' : 'devices.cancel'), onPress: onClose },
  {
    label: t(saving ? 'devices.saving' : 'devices.save'),
    onPress: save,
    tone: 'primary',
    disabled: saving || disabled,
    spin: saving,
  },
];

function Problem({ code, failed }: { code: string; failed: Key }) {
  const unknown = code === 'no_answer';
  const saved = code === 'server_changed';
  return (
    <div className="te-panel-warn" role="alert">
      <b>{t(saved ? 'devices.save.done' : unknown ? 'devices.save.unknown' : failed)}</b>
      {unknown && <span>{t('devices.save.check')}</span>}
      {code === 'record_unread' && <span>{t('devices.save.nothing')}</span>}
      {saved && <span>{t('devices.save.changedMore')}</span>}
    </div>
  );
}

const fold = (name: string) => name.trim().toLocaleLowerCase('vi');

function NameBox(props: BoxProps & { element?: number }) {
  const { device, devices, element, onClose } = props;
  const channel = element === undefined ? undefined : device.channels?.find((c) => c.element === element);
  const before = element === undefined ? device.name : (channel?.label ?? '');
  const [name, setName] = useState(before);
  const [invalid, setInvalid] = useState<Key | null>(null);
  const { saving, problem, setProblem, run } = useChange(props, 'devices.save.failed');

  const save = () => {
    const typed = name.trim();
    const rows = devices.listing.kind === 'rows' ? devices.listing.rows : [];
    const others =
      element === undefined
        ? rows.filter((d) => d.id !== device.id).map((d) => d.name)
        : (device.channels ?? []).filter((c) => c.element !== element).map((c) => c.label);
    if (!typed) return setInvalid('devices.name.empty');
    if (others.some((other) => fold(other) === fold(typed))) return setInvalid('devices.name.taken');
    if (typed === before) return onClose();
    void run(() =>
      element === undefined
        ? identity.devicesRename(device.id, typed)
        : identity.devicesRenameChannel(device.id, element, typed),
    );
  };

  const taken = problem === 'name_taken';
  const shown = invalid ?? (taken ? 'devices.name.taken' : null);
  return (
    <Dialog
      title={t(element === undefined ? 'devices.rename' : 'devices.rename.channel')}
      onClose={onClose}
      // Saved already: there is nothing to send again.
      actions={
        problem === 'server_changed'
          ? [{ label: t('devices.close'), onPress: onClose, tone: 'primary' as const }]
          : buttons(saving, onClose, save)
      }
    >
      <form
        className="te-form"
        noValidate
        onSubmit={(e) => {
          e.preventDefault();
          if (!saving) save();
        }}
      >
        <TextField
          label={t('devices.name')}
          value={name}
          maxLength={64}
          autoComplete="off"
          readOnly={saving}
          onChange={(next) => {
            setName(next);
            setInvalid(null);
            setProblem(null);
          }}
          error={shown ? t(shown) : undefined}
        />
        {problem && !taken && <Problem code={problem} failed="devices.save.failed" />}
        <button type="submit" hidden />
      </form>
    </Dialog>
  );
}

/** The groups of the location. A device cannot be taken out of every group, only moved. */
function RoomBox(props: BoxProps) {
  const { device, onClose } = props;
  const [rooms, setRooms] = useState<Room[] | null | 'failed'>(null);
  const current = roomOf(device);
  const [chosen, setChosen] = useState<string | null>(null);
  const { saving, problem, run } = useChange(props, 'devices.room.failed');
  useEffect(() => {
    let alive = true;
    identity
      .devicesRooms()
      .then((list) => alive && setRooms(list ?? []))
      .catch(() => alive && setRooms('failed'));
    return () => {
      alive = false;
    };
  }, []);

  const list = Array.isArray(rooms) ? rooms : [];
  const selected = chosen ?? (current === null ? '' : (list.find((r) => r.name === current)?.id ?? null));
  const options = [...(current === null ? [{ id: '', name: t('devices.room.none') }] : []), ...list];
  const changed = chosen !== null && chosen !== '' && list.find((r) => r.id === chosen)?.name !== current;

  if (rooms === 'failed' || (Array.isArray(rooms) && rooms.length === 0)) {
    return (
      <Dialog title={t('devices.room.change')} onClose={onClose} actions={[{ label: t('devices.close'), onPress: onClose, tone: 'primary' }]}>
        <p className="te-note">{t(rooms === 'failed' ? 'devices.error.title' : 'devices.room.empty')}</p>
      </Dialog>
    );
  }
  return (
    <Dialog
      title={t('devices.room.change')}
      onClose={onClose}
      actions={buttons(saving, onClose, () => void run(() => identity.devicesSetRoom(device.id, chosen!)), !changed)}
    >
      {rooms === null ? (
        <p className="te-note" role="status">
          {t('devices.room.loading')}
        </p>
      ) : (
        <div className="te-choices" role="radiogroup" aria-label={t('devices.room.label')}>
          {options.map((room) => (
            <label key={room.id} className="te-choice">
              <input
                type="radio"
                name="te-room"
                checked={selected === room.id}
                disabled={saving}
                onChange={() => setChosen(room.id)}
              />
              <span>{room.name}</span>
            </label>
          ))}
        </div>
      )}
      {problem && <Problem code={problem} failed="devices.room.failed" />}
    </Dialog>
  );
}

interface DeleteProps {
  /** A command of this device went unanswered: it may not be reachable to be reset. */
  unanswered: boolean;
  onDeleted: () => void;
}

/** The question before a delete. "Huỷ" and the red button are at the two ends. */
function DeleteBox(props: BoxProps & DeleteProps) {
  const { device, devices, onClose, unanswered, onDeleted } = props;
  const { saving, problem, run } = useChange(props, 'devices.delete.failed');
  const remove = () =>
    void run(async () => {
      try {
        await identity.devicesDelete(device.id);
      } catch (code) {
        // "Not found" for a device the list no longer has either: it was deleted after all.
        if (String(code) !== 'not_found') throw code;
        const rows = await devices.reload();
        if (!rows || rows.some((d) => d.id === device.id)) throw code;
      }
    }, onDeleted);
  const refused = problem === 'not_allowed';
  const actions: DialogAction[] = refused
    ? [{ label: t('devices.close'), onPress: onClose, tone: 'primary' }]
    : [
        { label: t(saving ? 'devices.close' : 'devices.cancel'), onPress: onClose },
        {
          label: t(saving ? 'devices.deleting' : problem ? 'devices.retry' : 'devices.delete'),
          onPress: remove,
          tone: 'danger',
          disabled: saving,
          spin: saving,
        },
      ];
  return (
    <Dialog title={t('devices.delete.title', { name: device.name })} onClose={onClose} actions={actions} spread={!refused}>
      {problem === null ? (
        <>
          <p className="te-note">{t('devices.delete.leaves')}</p>
          <p className="te-note">{t('devices.delete.lesson')}</p>
          {(isOffline(device) || unanswered) && (
            <div className="te-panel-warn">
              <b>{t(isOffline(device) ? 'devices.offline.title' : 'devices.silent')}</b>
              <span>{t('devices.delete.reset')}</span>
            </div>
          )}
        </>
      ) : refused ? (
        <p className="te-note" role="alert">
          {t('devices.delete.hub')}
        </p>
      ) : problem === 'no_answer' ? (
        <Problem code={problem} failed="devices.delete.failed" />
      ) : (
        <div className="te-panel-warn" role="alert">
          <b>{t('devices.delete.failed')}</b>
          <span>{t('devices.delete.still')}</span>
        </div>
      )}
    </Dialog>
  );
}

export function EditBox({ ask, unanswered, onDeleted, ...props }: BoxProps & DeleteProps & { ask: Ask }) {
  useLang();
  if (ask.kind === 'delete') return <DeleteBox {...props} unanswered={unanswered} onDeleted={onDeleted} />;
  if (ask.kind === 'room') return <RoomBox {...props} />;
  return <NameBox {...props} element={ask.kind === 'channel' ? ask.element : undefined} />;
}

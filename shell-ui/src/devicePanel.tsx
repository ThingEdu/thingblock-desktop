import { useEffect, useRef, useState } from 'react';

import type { DeviceRow } from './account/identity';
import type { Ask } from './deviceEdit';
import { isOffline, KINDS, OTHER, PowerSwitch, roomOf, Status } from './devices';
import { t, useLang } from './i18n';
import { Icon, IconBox } from './ui';
import { sendKey, type ClassDevices } from './useClassDevices';

/** One command when the slider is let go (the browser's `change`), not one per step on the way. */
function Brightness({
  value,
  unconfirmed,
  offline,
  onSet,
}: {
  value: number | undefined;
  unconfirmed: boolean;
  offline: boolean;
  onSet: (value: number) => void;
}) {
  const [draft, setDraft] = useState<number | null>(null);
  const input = useRef<HTMLInputElement>(null);
  const set = useRef(onSet);
  set.current = onSet;
  useEffect(() => {
    const node = input.current!;
    const release = () => {
      setDraft(null);
      set.current(Number(node.value));
    };
    node.addEventListener('change', release);
    return () => node.removeEventListener('change', release);
  }, []);
  const shown = draft ?? value;
  return (
    <div className="te-panel-level">
      <span>{t('devices.brightness')}</span>
      {unconfirmed && <span className="te-panel-quiet">{t('devices.state.notConfirmed')}</span>}
      <b>{shown === undefined ? '—' : `${Math.round(shown)}%`}</b>
      <input
        ref={input}
        type="range"
        min={0}
        max={100}
        aria-label={t('devices.brightness')}
        value={shown ?? 0}
        disabled={offline}
        onChange={(e) => setDraft(Number(e.target.value))}
      />
    </div>
  );
}

/** The side panel of one device; the list stays visible beside it. */
export function DevicePanel({
  device,
  gone,
  devices,
  onClose,
  onAsk,
  onProgram,
  canRename,
}: {
  canRename: boolean;
  device: DeviceRow;
  /** No longer in the list that was last read: nothing can be done with it. */
  gone: boolean;
  devices: ClassDevices;
  onClose: () => void;
  onAsk: (ask: Ask) => void;
  onProgram?: (id: string) => Promise<void>;
}) {
  useLang();
  const kind = KINDS[device.kind] ?? OTHER;
  const channels = device.channels ?? [];
  const isHub = device.kind === 'gateway';
  const switchable = !isHub && (device.capabilities ?? []).includes('power');
  const many = switchable && channels.length >= 2;
  const only = channels.length === 1 ? channels[0].element : null;
  const offline = isOffline(device);
  const onlySend = devices.sends[sendKey(device.id, only)];
  const level = devices.levels[device.id];
  const elements = many ? channels.map((c) => c.element) : [only];
  const failed = elements
    .map((element) => ({ element, send: devices.sends[sendKey(device.id, element)] }))
    .filter(({ send }) => send?.status === 'failed');
  const silent = !offline && switchable && (failed.length > 0 || level?.status === 'failed');
  const retry = () => {
    for (const { element, send } of failed) void devices.send(device.id, element, send!.on);
    if (level?.status === 'failed') void devices.brightness(device.id, level.value);
  };

  const close = useRef<HTMLButtonElement>(null);
  useEffect(() => {
    const before = document.activeElement as HTMLElement | null;
    close.current?.focus();
    return () => before?.focus?.();
  }, [device.id]);

  return (
    <>
      <div className="te-panel-outside" data-testid="te-panel-outside" onClick={onClose} />
      <aside className="te-panel" role="dialog" aria-label={device.name}>
        <header>
          <IconBox icon={kind.icon} tone={kind.tone} />
          <span className="te-dev-name">
            <b title={device.name}>{device.name}</b>
            {!gone && offline && <Status power={device.power} offline onRetry={retry} />}
            {switchable && !many && !gone && !offline && silent && (
              // The one "Thử lại" is in the box below.
              <span className="te-dev-status te-dev-status-bad">{t('devices.state.noAnswer')}</span>
            )}
            {switchable && !many && !gone && !offline && !silent && (
              <Status power={device.power} send={onlySend} onRetry={retry} />
            )}
          </span>
          {!gone && canRename && (
            <button
              type="button"
              className="te-icon-btn"
              aria-label={t('devices.rename.of', { name: device.name })}
              onClick={() => onAsk({ kind: 'rename', id: device.id })}
            >
              <Icon name="edit" size={18} />
            </button>
          )}
          <button ref={close} type="button" className="te-icon-btn" aria-label={t('devices.close')} onClick={onClose}>
            <Icon name="close" size={20} />
          </button>
        </header>

        {gone ? (
          <p className="te-panel-warn" role="status">
            {t('devices.gone')}
          </p>
        ) : (
          <div className="te-panel-body">
            {offline && switchable && (
              <div className="te-panel-warn" role="status">
                <b>{t('devices.offline.title')}</b>
                <span>{t('devices.offline.hint')}</span>
              </div>
            )}
            {silent && (
              <div className="te-panel-warn" role="status">
                <b>{t('devices.silent')}</b>
                <button type="button" className="te-link" onClick={retry}>
                  {t('devices.send.retry')}
                </button>
              </div>
            )}
            {many &&
              channels.map((channel) => {
                const send = devices.sends[sendKey(device.id, channel.element)];
                const label = channel.label || String(channel.element);
                return (
                  <div key={channel.element} className="te-panel-row">
                    <span className="te-panel-label" title={label}>
                      {label}
                    </span>
                    {canRename && (
                      <button
                        type="button"
                        className="te-icon-btn"
                        aria-label={t('devices.rename.of', { name: label })}
                        onClick={() => onAsk({ kind: 'channel', id: device.id, element: channel.element })}
                      >
                        <Icon name="edit" size={16} />
                      </button>
                    )}
                    <PowerSwitch
                      label={`${device.name} · ${label}`}
                      confirmed={channel.confirmed}
                      power={channel.power}
                      send={send}
                      offline={offline}
                      onPress={(on) => void devices.send(device.id, channel.element, on)}
                    />
                  </div>
                );
              })}
            {switchable && !many && (
              <div className="te-panel-row">
                <span className="te-panel-label">{t('devices.power')}</span>
                <PowerSwitch
                  confirmed={channels[0]?.confirmed}
                  label={device.name}
                  power={device.power}
                  send={onlySend}
                  offline={offline}
                  onPress={(on) => void devices.send(device.id, only, on)}
                />
              </div>
            )}
            {!isHub && (device.capabilities ?? []).includes('brightness') && (
              <Brightness
                // Only while it is on its way: not confirmed, it is back to what the list says.
                value={offline ? undefined : level?.status === 'sending' ? level.value : device.brightness}
                unconfirmed={level?.status === 'unconfirmed'}
                offline={offline}
                onSet={(value) => void devices.brightness(device.id, value)}
              />
            )}
            <div className="te-panel-row">
              <span className="te-panel-label te-panel-quiet">{t('devices.room.label')}</span>
              <b>{roomOf(device) ?? t('devices.room.none')}</b>
              <button
                type="button"
                className="te-link"
                aria-label={t('devices.room.change')}
                onClick={() => onAsk({ kind: 'room', id: device.id })}
              >
                {t('devices.location.change')}
              </button>
            </div>
            <div className="te-panel-row">
              <span className="te-panel-label te-panel-quiet">{t('devices.kind.label')}</span>
              <b>{many ? t('devices.kind.channels', { kind: t(kind.name), n: channels.length }) : t(kind.name)}</b>
            </div>
          </div>
        )}

        <footer>
          {!gone && isHub && <p className="te-panel-reason">{t('devices.delete.hub')}</p>}
          {!gone && switchable && onProgram && (
            <button type="button" className="te-panel-program" onClick={() => void onProgram(device.id)}>
              <Icon name="blocks" size={18} />
              {t('devices.program')}
            </button>
          )}
          {!gone && !isHub && (
            <button type="button" className="te-panel-delete" onClick={() => onAsk({ kind: 'delete', id: device.id })}>
              <Icon name="trash" size={16} />
              {t('devices.delete.device')}
            </button>
          )}
        </footer>
      </aside>
    </>
  );
}

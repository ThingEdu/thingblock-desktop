import { useCallback, useEffect, useRef, useState, type KeyboardEvent, type ReactNode } from 'react';

import { Icon } from './icons';
import { usePress, type Press } from './usePress';

export function Switch({
  checked,
  label,
  onToggle,
  disabled,
}: {
  checked: boolean;
  label: string;
  onToggle: Press;
  disabled?: boolean;
}) {
  const { pending, press } = usePress(onToggle);
  return (
    <button
      type="button"
      role="switch"
      className="te-switch"
      aria-checked={checked}
      aria-label={label}
      disabled={disabled || pending}
      onClick={press}
    >
      <span className="te-switch-track" aria-hidden="true" />
    </button>
  );
}

export interface Option<T extends string> {
  value: T;
  label: string;
}

/** Two or three choices side by side (Tiếng Việt / English). Arrow keys move the choice. */
export function SegmentedControl<T extends string>({
  label,
  options,
  value,
  onChange,
}: {
  label: string;
  options: readonly Option<T>[];
  value: T;
  onChange: (value: T) => void;
}) {
  const group = useRef<HTMLDivElement>(null);
  const onKeyDown = (e: KeyboardEvent) => {
    const step = e.key === 'ArrowRight' || e.key === 'ArrowDown' ? 1 : e.key === 'ArrowLeft' || e.key === 'ArrowUp' ? -1 : 0;
    if (!step) return;
    e.preventDefault();
    const from = options.findIndex((o) => o.value === value);
    const to = (from + step + options.length) % options.length;
    onChange(options[to].value);
    group.current?.querySelectorAll<HTMLButtonElement>('[role="radio"]')[to]?.focus();
  };
  return (
    <div ref={group} className="te-seg" role="radiogroup" aria-label={label} onKeyDown={onKeyDown}>
      {options.map((o) => (
        <button
          key={o.value}
          type="button"
          role="radio"
          aria-checked={o.value === value}
          tabIndex={o.value === value ? 0 : -1}
          onClick={() => onChange(o.value)}
        >
          {o.label}
        </button>
      ))}
    </div>
  );
}

/** The first letter of a name, as one upper-case character (accents kept). */
export function initial(name: string): string {
  return (Array.from(name.trim().normalize('NFC'))[0] ?? '').toLocaleUpperCase('vi');
}

/** The round letter. With `onPress` it is the 44 button of the home screen; without, the 76 one. */
export function Avatar({ name, label, onPress }: { name: string; label?: string; onPress?: () => void }) {
  return onPress ? (
    <button type="button" className="te-avatar" aria-label={label} title={label} onClick={onPress}>
      {initial(name)}
    </button>
  ) : (
    <span className="te-avatar te-avatar-large" aria-hidden="true">
      {initial(name)}
    </span>
  );
}

/**
 * A pill button that drops a short list: a choice (give `value`) or commands (leave it out).
 * Esc, a click outside and Tab close it; arrow keys move inside it.
 */
export function Menu<T extends string>({
  trigger,
  options,
  value,
  onSelect,
  align = 'end',
}: {
  trigger: ReactNode;
  options: readonly Option<T>[];
  value?: T;
  onSelect: (value: T) => void;
  align?: 'start' | 'end';
}) {
  const [open, setOpen] = useState(false);
  const button = useRef<HTMLButtonElement>(null);
  const list = useRef<HTMLDivElement>(null);

  const close = useCallback(() => {
    setOpen(false);
    button.current?.focus();
  }, []);
  const items = () => Array.from(list.current?.querySelectorAll<HTMLButtonElement>('button') ?? []);

  useEffect(() => {
    if (!open) return;
    const all = items();
    (all.find((i) => i.getAttribute('aria-checked') === 'true') ?? all[0])?.focus();
    const onKey = (e: globalThis.KeyboardEvent) => {
      if (e.key === 'Escape') {
        e.preventDefault();
        close();
      } else if (e.key === 'Tab') {
        close();
      } else if (e.key === 'ArrowDown' || e.key === 'ArrowUp') {
        e.preventDefault();
        const now = items();
        const at = now.indexOf(document.activeElement as HTMLButtonElement);
        const step = e.key === 'ArrowDown' ? 1 : -1;
        now[(at + step + now.length) % now.length]?.focus();
      }
    };
    document.addEventListener('keydown', onKey, true);
    return () => document.removeEventListener('keydown', onKey, true);
  }, [open, close]);

  return (
    <span className="te-menu">
      <button
        ref={button}
        type="button"
        className="te-select"
        aria-haspopup="menu"
        aria-expanded={open}
        onClick={() => setOpen((o) => !o)}
      >
        {trigger}
        <Icon name="down" size={18} stroke={2} />
      </button>
      {open && (
        <>
          <div className="te-menu-outside" data-testid="te-menu-outside" onClick={close} />
          <div ref={list} className={`te-pop te-pop-${align}`} role="menu">
            {options.map((o) => (
              <button
                key={o.value}
                type="button"
                // Without a `value` the items are commands, not a choice.
                role={value === undefined ? 'menuitem' : 'menuitemradio'}
                aria-checked={value === undefined ? undefined : o.value === value}
                tabIndex={-1}
                onClick={() => {
                  close();
                  onSelect(o.value);
                }}
              >
                {o.label}
                {o.value === value && <Icon name="check" size={20} stroke={2.2} />}
              </button>
            ))}
          </div>
        </>
      )}
    </span>
  );
}

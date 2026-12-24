import { Fragment, useCallback, useEffect, useLayoutEffect, useRef, useState, type KeyboardEvent, type ReactNode } from 'react';

import { Icon, type IconName } from './icons';
import { usePress, type Press } from './usePress';

export function Switch({
  checked,
  label,
  onToggle,
  disabled,
  unknown,
}: {
  /** Neither way is known: drawn in the middle, pressable. */
  unknown?: boolean;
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
      data-unknown={unknown ? '' : undefined}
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
  /** A second, quieter part of a menu entry, e.g. how many things are behind it. */
  detail?: string;
  /** For a menu of commands: its picture, a destructive one, one that is closed and why. */
  icon?: IconName;
  bad?: boolean;
  disabled?: boolean;
  note?: string;
  /** A line above it. */
  divided?: boolean;
}

/** Chips of which one is chosen (Tiếng Việt / English). Arrow keys move the choice. */
export function ChipGroup<T extends string>({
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
    <div ref={group} className="te-chips" role="radiogroup" aria-label={label} onKeyDown={onKeyDown}>
      {options.map((o) => (
        <button
          key={o.value}
          type="button"
          className="te-chip"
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

/** The round letter beside a name. */
export function Avatar({ name }: { name: string }) {
  return (
    <span className="te-avatar" aria-hidden="true">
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
  icon,
  label,
  className,
  disabled,
  heading,
}: {
  /** A quiet line over the entries. */
  heading?: string;
  /** With it, `trigger` is the whole content of the button: no arrow is added. */
  className?: string;
  disabled?: boolean;
  trigger?: ReactNode;
  /** Instead of `trigger`: one icon with no arrow, named `label` for screen readers. */
  icon?: IconName;
  label?: string;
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
  const items = () => Array.from(list.current?.querySelectorAll<HTMLButtonElement>('button:not(:disabled)') ?? []);
  // Near the bottom of the window the list goes up instead, so none of it is out of reach.
  const [up, setUp] = useState(false);
  useLayoutEffect(() => {
    if (!open) return setUp(false);
    const node = list.current;
    if (node && node.getBoundingClientRect().bottom > window.innerHeight) setUp(true);
  }, [open]);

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
        className={className ?? (icon ? 'te-icon-btn' : 'te-select')}
        disabled={disabled}
        aria-label={label}
        aria-haspopup="menu"
        aria-expanded={open}
        onClick={() => setOpen((o) => !o)}
      >
        {icon ? (
          <Icon name={icon} size={20} />
        ) : className ? (
          trigger
        ) : (
          <>
            {trigger}
            <Icon name="down" size={16} />
          </>
        )}
      </button>
      {open && (
        <>
          <div className="te-menu-outside" data-testid="te-menu-outside" onClick={close} />
          <div ref={list} className={`te-pop te-pop-${align}${up ? ' te-pop-up' : ''}`} role="menu">
            {heading && (
              <span className="te-pop-heading" role="presentation">
                {heading}
              </span>
            )}
            {options.map((o) => (
              <Fragment key={o.value}>
                {o.divided && <hr />}
                <button
                  type="button"
                  // Without a `value` the items are commands, not a choice.
                  role={value === undefined ? 'menuitem' : 'menuitemradio'}
                  aria-checked={value === undefined ? undefined : o.value === value}
                  className={o.bad ? 'te-bad' : undefined}
                  disabled={o.disabled}
                  tabIndex={-1}
                  onClick={() => {
                    close();
                    onSelect(o.value);
                  }}
                >
                  {o.icon && <Icon name={o.icon} size={18} />}
                  <span>{o.label}</span>
                  {o.detail && <small className="te-pop-detail">{o.detail}</small>}
                  {o.value === value && <Icon name="check" size={18} />}
                </button>
                {o.note && (
                  <p className="te-pop-note" role="presentation">
                    {o.note}
                  </p>
                )}
              </Fragment>
            ))}
          </div>
        </>
      )}
    </span>
  );
}

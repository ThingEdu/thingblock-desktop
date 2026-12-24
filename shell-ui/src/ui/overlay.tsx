import { useCallback, useEffect, useId, useRef, useState, type ReactNode } from 'react';
import { createPortal } from 'react-dom';

import { usePress, type Press } from './usePress';

export interface DialogAction {
  label: string;
  onPress: Press;
  /** `primary` and `danger` are filled. */
  tone?: 'default' | 'bad' | 'primary' | 'danger';
  disabled?: boolean;
  /** Its work is under way. */
  spin?: boolean;
}

export interface DialogProps {
  /** Keep the component mounted and turn this off to close: `onClosed` then tells when it is gone. */
  open?: boolean;
  title: string;
  /** Two sit side by side (the second in bold); three are stacked (the first in bold). */
  actions: readonly DialogAction[];
  /** Esc and a click on the dimmed background. Usually the same as "Huỷ". */
  onClose: () => void;
  /** Once, after the box has left the screen and the page behind is usable again. */
  onClosed?: () => void;
  /** The work is being done: Esc and the background do nothing. */
  busy?: boolean;
  /** The first button at the left end, the others at the right. */
  spread?: boolean;
  /** Added to the box, e.g. for a wider one. */
  className?: string;
  /** A field or a short line between the title and the buttons. */
  children?: ReactNode;
}

/** Fired on the window when a box opens: whatever is being held down no longer counts. */
export const DIALOG_OPEN_EVENT = 'te:dialog-open';

const FOCUSABLE =
  'button:not([disabled]), input:not([disabled]), select:not([disabled]), textarea:not([disabled]), a[href], [tabindex]:not([tabindex="-1"])';

/** A question in a box over the window. The page behind cannot be clicked or tabbed to. */
export function Dialog({ open = true, onClosed, ...rest }: DialogProps) {
  const wasOpen = useRef(open);
  const closed = useRef(onClosed);
  closed.current = onClosed;
  // Runs after the box's own clean-up, so the page is no longer inert and focus is back.
  useEffect(() => {
    if (wasOpen.current && !open) closed.current?.();
    wasOpen.current = open;
  }, [open]);
  return open ? <DialogBox {...rest} /> : null;
}

function DialogBox({ title, actions, onClose, busy, spread, className, children }: Omit<DialogProps, 'open' | 'onClosed'>) {
  const titleId = useId();
  const layer = useRef<HTMLDivElement>(null);
  const downOnScrim = useRef(false);
  // All buttons share one lock: while one action runs, the others and Esc wait.
  const next = useRef<Press>();
  const { pending, press } = usePress(() => next.current?.());
  const locked = pending || !!busy;
  const state = useRef({ locked, onClose });
  state.current = { locked, onClose };

  // Taken while rendering: `autoFocus` inside the box moves focus before any effect runs.
  const [before] = useState(() => document.activeElement as HTMLElement | null);

  useEffect(() => {
    window.dispatchEvent(new Event(DIALOG_OPEN_EVENT));
    const node = layer.current!;
    const hidden = Array.from(document.body.children).filter(
      (el) => el !== node && !el.hasAttribute('data-te-toast') && !el.hasAttribute('inert'),
    );
    hidden.forEach((el) => el.setAttribute('inert', ''));
    // A box to fill in gets the cursor; a plain question starts on its first button. (Not left to
    // `autoFocus`: it happens once, and this effect runs twice under StrictMode.)
    if (!node.contains(document.activeElement)) {
      const field = node.querySelector<HTMLElement>('.te-dialog-body input:not([disabled])');
      (field ?? node.querySelector<HTMLElement>('.te-dialog-actions button:not([disabled])') ?? node).focus();
    }
    const onKey = (e: KeyboardEvent) => {
      // A dialog opened on top of this one handles the keys.
      if (node.hasAttribute('inert') || e.isComposing) return;
      if (e.key === 'Escape') {
        e.preventDefault();
        if (!state.current.locked) state.current.onClose();
        return;
      }
      if (e.key !== 'Tab') return;
      const items = Array.from(node.querySelectorAll<HTMLElement>(FOCUSABLE));
      const first = items[0];
      const last = items[items.length - 1];
      const inside = node.contains(document.activeElement);
      if (!first) e.preventDefault();
      else if (e.shiftKey && (!inside || document.activeElement === first)) {
        e.preventDefault();
        last.focus();
      } else if (!e.shiftKey && (!inside || document.activeElement === last)) {
        e.preventDefault();
        first.focus();
      }
    };
    document.addEventListener('keydown', onKey, true);
    return () => {
      document.removeEventListener('keydown', onKey, true);
      hidden.forEach((el) => el.removeAttribute('inert'));
      before?.focus?.();
    };
  }, [before]);

  const stacked = actions.length > 2 && !spread;
  return createPortal(
    <div
      ref={layer}
      className="te-overlay"
      tabIndex={-1}
      onMouseDown={(e) => {
        downOnScrim.current = e.target === e.currentTarget;
      }}
      onClick={(e) => {
        // A drag that started in the box and ended outside is not a click on the background.
        if (e.target === e.currentTarget && downOnScrim.current && !locked) onClose();
      }}
    >
      <div className={className ? `te-dialog ${className}` : 'te-dialog'} role="alertdialog" aria-modal="true" aria-labelledby={titleId}>
        <h2 id={titleId}>{title}</h2>
        {children && <div className="te-dialog-body">{children}</div>}
        <div className={`te-dialog-actions${stacked ? ' te-dialog-stacked' : ''}${spread ? ' te-dialog-spread' : ''}`}>
          {actions.map((action) => (
            <button
              key={action.label}
              type="button"
              className={action.tone && action.tone !== 'default' ? `te-${action.tone}` : undefined}
              disabled={locked || action.disabled}
              onClick={() => {
                next.current = action.onPress;
                press();
              }}
            >
              {action.spin && <span className="te-spin" aria-hidden="true" />}
              {action.label}
            </button>
          ))}
        </div>
      </div>
    </div>,
    document.body,
  );
}

export const TOAST_MS = 2600;

export interface ToastMessage {
  text: string;
  /** A new number shows the same text again for the full time. */
  id: number;
}

/**
 * The dark line at the top edge. Keep it mounted and pass `null` when there is nothing to say, so
 * screen readers hear the next message.
 */
export function Toast({ message, onDone }: { message: ToastMessage | null; onDone: () => void }) {
  const done = useRef(onDone);
  done.current = onDone;
  useEffect(() => {
    if (!message) return;
    const timer = setTimeout(() => done.current(), TOAST_MS);
    return () => clearTimeout(timer);
  }, [message]);
  return createPortal(
    <div className="te-toast-layer" data-te-toast="" role="status">
      {message && (
        <p key={message.id} className="te-toast">
          {message.text}
        </p>
      )}
    </div>,
    document.body,
  );
}

/** `const { toast, showToast } = useToast();` and put `{toast}` once on the page. */
export function useToast() {
  const [message, setMessage] = useState<ToastMessage | null>(null);
  const count = useRef(0);
  const showToast = useCallback((text: string) => setMessage({ text, id: ++count.current }), []);
  const hide = useCallback(() => setMessage(null), []);
  return { toast: <Toast message={message} onDone={hide} />, showToast };
}

import {
  forwardRef,
  useId,
  useState,
  type InputHTMLAttributes,
  type ReactNode,
  type SyntheticEvent,
} from 'react';

import { FormPending } from './button';
import { Icon, type IconName } from './icons';
import { usePress, type Press } from './usePress';

/**
 * A column of fields. Enter in any box submits it (give it a `<Button type="submit">`), and it is
 * sent once: a second Enter or click while the promise runs does nothing.
 */
export function Form({ onSubmit, children, label }: { onSubmit: Press; children: ReactNode; label?: string }) {
  const { pending, press } = usePress(onSubmit);
  return (
    <FormPending.Provider value={pending}>
      <form
        className="te-form"
        noValidate
        aria-label={label}
        onSubmit={(e) => {
          e.preventDefault();
          press();
        }}
      >
        {children}
      </form>
    </FormPending.Provider>
  );
}

/** The red line under a box, with its icon. */
export function FieldError({ id, children }: { id?: string; children?: ReactNode }) {
  if (!children) return null;
  return (
    <p id={id} className="te-field-error" role="alert">
      <Icon name="alert" size={16} />
      <span>{children}</span>
    </p>
  );
}

export interface TextFieldProps extends Omit<InputHTMLAttributes<HTMLInputElement>, 'onChange' | 'value'> {
  label: string;
  value: string;
  onChange: (value: string) => void;
  error?: ReactNode;
  /** Inside the box, before the input. */
  icon?: IconName;
  /** Inside the box, after the input. */
  trailing?: ReactNode;
}

/** A 52 high box; its label sits on the top edge. */
export const TextField = forwardRef<HTMLInputElement, TextFieldProps>(function TextField(
  { label, value, onChange, error, icon, trailing, id, ...rest },
  ref,
) {
  const own = useId();
  const inputId = id ?? own;
  const errorId = `${inputId}-error`;
  return (
    <div className={`te-field${error ? ' te-field-invalid' : ''}`}>
      <label className="te-label" htmlFor={inputId}>
        {label}
      </label>
      <div className="te-field-box">
        {icon && <Icon name={icon} size={18} />}
        <input
          autoCapitalize="none"
          autoCorrect="off"
          spellCheck={false}
          autoComplete="off"
          {...rest}
          id={inputId}
          ref={ref}
          value={value}
          aria-invalid={error ? true : undefined}
          aria-describedby={error ? errorId : undefined}
          onChange={(e) => onChange(e.target.value)}
        />
        {trailing}
      </div>
      <FieldError id={errorId}>{error}</FieldError>
    </div>
  );
});

export const PasswordField = forwardRef<
  HTMLInputElement,
  Omit<TextFieldProps, 'type' | 'trailing'> & { showLabel: string; hideLabel: string }
>(function PasswordField({ showLabel, hideLabel, ...rest }, ref) {
  const [shown, setShown] = useState(false);
  return (
    <TextField
      {...rest}
      ref={ref}
      type={shown ? 'text' : 'password'}
      trailing={
        <button type="button" className="te-reveal" aria-pressed={shown} onClick={() => setShown((s) => !s)}>
          {shown ? hideLabel : showLabel}
        </button>
      }
    />
  );
});

export const CODE_LENGTH = 6;

/**
 * Upper-case letters and digits only, six at most. A Vietnamese input method can hand over accented
 * letters: the accent is dropped rather than the letter. Spaces and hyphens of a pasted code go.
 */
export function cleanCode(raw: string): string {
  return raw
    .normalize('NFD')
    .replace(/[đĐ]/g, 'D')
    .toUpperCase()
    .replace(/[^A-Z0-9]/g, '')
    .slice(0, CODE_LENGTH);
}

function caretToEnd(e: SyntheticEvent<HTMLInputElement>) {
  const input = e.currentTarget;
  input.setSelectionRange(input.value.length, input.value.length);
}

export interface CodeFieldProps {
  label: string;
  value: string;
  onChange: (value: string) => void;
  error?: ReactNode;
  autoFocus?: boolean;
  disabled?: boolean;
  /** The boxes speak for themselves: the label is for screen readers only. */
  labelHidden?: boolean;
}

/** Six boxes drawn over one real input, so typing, pasting and one-time-code fill just work. */
export const CodeField = forwardRef<HTMLInputElement, CodeFieldProps>(function CodeField(
  { label, value, onChange, error, autoFocus, disabled, labelHidden },
  ref,
) {
  const id = useId();
  const errorId = `${id}-error`;
  // While an input method is composing, rewriting the text would double letters: clean at the end.
  const [composing, setComposing] = useState<string | null>(null);
  const shown = cleanCode(composing ?? value);
  const current = Math.min(shown.length, CODE_LENGTH - 1);
  return (
    <div className={`te-field te-code-field${error ? ' te-field-invalid' : ''}`}>
      <label className={labelHidden ? 'te-label te-visually-hidden' : 'te-label'} htmlFor={id}>
        {label}
      </label>
      <div className="te-code">
        <input
          id={id}
          ref={ref}
          className="te-code-input"
          value={composing ?? value}
          autoFocus={autoFocus}
          disabled={disabled}
          autoComplete="one-time-code"
          autoCapitalize="characters"
          autoCorrect="off"
          spellCheck={false}
          inputMode="text"
          aria-invalid={error ? true : undefined}
          aria-describedby={error ? errorId : undefined}
          onFocus={caretToEnd}
          onClick={caretToEnd}
          onCompositionStart={(e) => setComposing(e.currentTarget.value)}
          onCompositionEnd={(e) => {
            setComposing(null);
            onChange(cleanCode(e.currentTarget.value));
          }}
          onChange={(e) => {
            if (composing === null) onChange(cleanCode(e.target.value));
            else setComposing(e.target.value);
          }}
        />
        {Array.from({ length: CODE_LENGTH }, (_, i) => (
          <span key={i} className={`te-code-cell${i === current ? ' te-code-current' : ''}`} aria-hidden="true">
            {shown[i] ?? ''}
          </span>
        ))}
      </div>
      <FieldError id={errorId}>{error}</FieldError>
    </div>
  );
});

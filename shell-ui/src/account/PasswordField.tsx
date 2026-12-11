import { useId, useState, type Ref } from 'react';

import { t, useLang } from '../i18n';
import { ErrorLine } from './parts';

interface Props {
  label: string;
  value: string;
  onChange: (value: string) => void;
  autoComplete: 'current-password' | 'new-password';
  autoFocus?: boolean;
  describedBy?: string;
  inputRef?: Ref<HTMLInputElement>;
  /** Shown under the box, e.g. when it was left empty. */
  error?: string;
}

/** A password box with the "Hiện / Ẩn" button. */
export function PasswordField({ label, value, onChange, autoComplete, autoFocus, describedBy, inputRef, error }: Props) {
  useLang();
  const id = useId();
  const [shown, setShown] = useState(false);
  return (
    <div className="field">
      <label htmlFor={id}>{label}</label>
      <div className="field-row">
        <input
          id={id}
          ref={inputRef}
          autoFocus={autoFocus}
          type={shown ? 'text' : 'password'}
          value={value}
          autoComplete={autoComplete}
          autoCapitalize="none"
          autoCorrect="off"
          spellCheck={false}
          aria-describedby={describedBy}
          aria-invalid={error ? true : undefined}
          onChange={(e) => onChange(e.target.value)}
        />
        <button type="button" className="link-button" aria-pressed={shown} onClick={() => setShown((s) => !s)}>
          {shown ? t('login.hide') : t('login.show')}
        </button>
      </div>
      <ErrorLine>{error}</ErrorLine>
    </div>
  );
}

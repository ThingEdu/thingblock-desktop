import { useId, useState } from 'react';

interface Props {
  label: string;
  value: string;
  onChange: (value: string) => void;
  autoComplete: 'current-password' | 'new-password';
  autoFocus?: boolean;
  describedBy?: string;
}

/** A password box with the "Hiện / Ẩn" button. */
export function PasswordField({ label, value, onChange, autoComplete, autoFocus, describedBy }: Props) {
  const id = useId();
  const [shown, setShown] = useState(false);
  return (
    <div className="field">
      <label htmlFor={id}>{label}</label>
      <div className="field-row">
        <input
          id={id}
          autoFocus={autoFocus}
          type={shown ? 'text' : 'password'}
          value={value}
          autoComplete={autoComplete}
          autoCapitalize="none"
          autoCorrect="off"
          spellCheck={false}
          aria-describedby={describedBy}
          onChange={(e) => onChange(e.target.value)}
        />
        <button type="button" className="link-button" aria-pressed={shown} onClick={() => setShown((s) => !s)}>
          {shown ? 'Ẩn' : 'Hiện'}
        </button>
      </div>
    </div>
  );
}

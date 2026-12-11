import { useId } from 'react';

import { t, useLang } from '../i18n';
import { SUPPORT } from './strings';

export function ErrorLine({ id, children }: { id?: string; children?: React.ReactNode }) {
  if (!children) return null;
  return (
    <p id={id} className="error" role="alert">
      <span aria-hidden="true">⚠ </span>
      {children}
    </p>
  );
}

export function Notice({ children }: { children?: React.ReactNode }) {
  if (!children) return null;
  return (
    <p className="notice" role="status">
      {children}
    </p>
  );
}

interface SubmitProps {
  label: string;
  busyLabel: string;
  busy: boolean;
  slow: boolean;
  onCancel: () => void;
  disabled?: boolean;
}

/** The main button of a screen: "Đang …" while sending, and "Huỷ" after five seconds. */
export function SubmitRow({ label, busyLabel, busy, slow, onCancel, disabled }: SubmitProps) {
  useLang();
  return (
    <div className="submit-row">
      <button type="submit" className="primary" disabled={busy || disabled}>
        {busy ? busyLabel : label}
      </button>
      {busy && slow && (
        <button type="button" className="secondary" onClick={onCancel}>
          {t('login.cancel')}
        </button>
      )}
    </div>
  );
}

/** One box for the 6-character code: upper case, no spaces or hyphens, paste welcome. */
export function CodeField({
  value,
  onChange,
  hint,
  describedBy,
}: {
  value: string;
  onChange: (value: string) => void;
  hint: string;
  describedBy?: string;
}) {
  const id = useId();
  const hintId = `${id}-hint`;
  return (
    <div className="field">
      <label htmlFor={id}>Mã 6 ký tự</label>
      <input
        id={id}
        className="code-input"
        value={value}
        autoFocus
        autoComplete="one-time-code"
        autoCapitalize="characters"
        autoCorrect="off"
        spellCheck={false}
        inputMode="text"
        aria-describedby={[hintId, describedBy].filter(Boolean).join(' ')}
        onChange={(e) => onChange(e.target.value.replace(/[\s-]/g, '').toUpperCase())}
      />
      <p id={hintId} className="hint">
        {hint}
      </p>
    </div>
  );
}

export const CODE_HINT = 'Chép mã trong thư rồi dán vào đây.';

interface HelpProps {
  email: string;
  onEditEmail: () => void;
  onResend: () => void;
  resendDisabled: boolean;
  /** Only the activation code has "Đã nhập mã rồi? Đăng nhập". */
  onSignIn?: () => void;
}

/** "Không thấy thư?", open from the start. */
export function NoMailHelp({ email, onEditEmail, onResend, resendDisabled, onSignIn }: HelpProps) {
  return (
    <details className="help" open>
      <summary>Không thấy thư?</summary>
      <ol>
        <li>Đợi 1–2 phút.</li>
        <li>Xem mục Thư rác (Spam) và Quảng cáo (Promotions), tìm "Rogo".</li>
        <li>
          Email đúng chưa? <strong>{email}</strong>{' '}
          <button type="button" className="link-button" onClick={onEditEmail}>
            Sửa email
          </button>
        </li>
        <li>
          Vẫn chưa có:{' '}
          <button type="button" className="secondary small" onClick={onResend} disabled={resendDisabled}>
            Gửi mã mới
          </button>
        </li>
        <li>
          Email của trường hoặc cơ quan có thể chặn thư lạ. Hãy dùng email cá nhân, hoặc nhờ bộ phận IT cho
          phép no-reply@rogo.com.vn.
        </li>
        <li>Cần giúp: {SUPPORT}.</li>
        {onSignIn && (
          <li>
            Đã nhập mã rồi?{' '}
            <button type="button" className="link-button" onClick={onSignIn}>
              Đăng nhập
            </button>
          </li>
        )}
      </ol>
    </details>
  );
}

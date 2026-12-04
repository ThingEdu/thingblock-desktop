import { useEffect, useRef, useState } from 'react';

import {
  identity,
  type IdentityError,
  type ResendResult,
} from './identity';
import { CODE_HINT, CodeField, ErrorLine, Notice, NoMailHelp, SubmitRow } from './parts';
import { PasswordField } from './PasswordField';
import {
  changeError,
  codeError,
  forgotError,
  loginError,
  resetError,
} from './strings';
import { clock, useCall, useCountdown } from './useCall';

export interface Remember {
  remember: boolean;
  setRemember: (value: boolean) => void;
}

// ---- B1 ---------------------------------------------------------------------------------------

export interface LoginProps extends Remember {
  initialLogin: string;
  notice?: string;
  onSignedIn: (login: string) => void;
  onNeedCode: (email: string) => void;
  onPasswordChange: (login: string) => void;
  onForgot: (email: string) => void;
  onCreate: () => void;
}

export function LoginView(props: LoginProps) {
  const [login, setLogin] = useState(props.initialLogin);
  const [password, setPassword] = useState('');
  const [error, setError] = useState<IdentityError | null>(null);
  const [joinProblem, setJoinProblem] = useState<string | null>(null);
  const [missing, setMissing] = useState<'login' | 'password' | null>(null);
  const passwordBox = useRef<HTMLInputElement>(null);
  const call = useCall();
  const hasAt = login.includes('@');

  const submit = async (e: React.FormEvent) => {
    e.preventDefault();
    if (call.busy) return;
    if (!login.trim() || !password) {
      // Say which box is empty and put the cursor there.
      const which = login.trim() ? 'password' : 'login';
      setMissing(which);
      (which === 'login' ? document.getElementById('login-id') : passwordBox.current)?.focus();
      return;
    }
    setMissing(null);
    setError(null);
    const sent = password;
    // The password leaves the screen's state as soon as it is sent.
    setPassword('');
    const result = await call.run(() => identity.login(login, sent, props.remember));
    if (result.status === 'error') {
      setError(result.error);
    } else if (result.status === 'ok') {
      const outcome = result.value;
      if (outcome.next === 'signed_in') props.onSignedIn(login.trim());
      else if (outcome.next === 'need_code') props.onNeedCode(outcome.email);
      else props.onPasswordChange(login.trim());
    }
  };

  const openJoin = async () => {
    setJoinProblem(null);
    try {
      const opened = await identity.openWeb('join');
      if (!opened.opened) setJoinProblem(opened.url);
    } catch {
      setJoinProblem('');
    }
  };

  return (
    <form onSubmit={submit} noValidate>
      {props.notice && <Notice>{props.notice}</Notice>}
      <div className="field">
        <label htmlFor="login-id">Email hoặc tên đăng nhập</label>
        <input
          id="login-id"
          value={login}
          autoFocus={!props.initialLogin}
          autoComplete="username"
          autoCapitalize="none"
          autoCorrect="off"
          spellCheck={false}
          aria-describedby="login-id-hint"
          aria-invalid={missing === 'login'}
          onChange={(e) => {
            setLogin(e.target.value);
            setMissing(null);
          }}
        />
        <p id="login-id-hint" className="hint">
          Học sinh gõ mã của em, ví dụ tb100001.
        </p>
        <ErrorLine>{missing === 'login' && 'Nhập email hoặc tên đăng nhập.'}</ErrorLine>
        {login.trim() !== '' && !hasAt && (
          <p className="hint">Em quên mật khẩu? Nhờ mentor đặt lại cho em.</p>
        )}
      </div>
      <PasswordField
        label="Mật khẩu"
        value={password}
        onChange={(value) => {
          setPassword(value);
          setMissing(null);
        }}
        autoComplete="current-password"
        autoFocus={props.initialLogin !== ''}
        inputRef={passwordBox}
        error={missing === 'password' ? 'Nhập mật khẩu.' : undefined}
      />
      <div className="check">
        <input
          id="remember"
          type="checkbox"
          checked={props.remember}
          onChange={(e) => props.setRemember(e.target.checked)}
        />
        <label htmlFor="remember">Ghi nhớ tôi trên máy này</label>
        <p className="hint">Chỉ bật trên máy của riêng bạn.</p>
      </div>
      <ErrorLine>{error && loginError(error, hasAt)}</ErrorLine>
      {error?.code === 'invalid_credentials' && hasAt && (
        <p>
          <button type="button" className="link-button" onClick={() => props.onForgot(login)}>
            Quên mật khẩu?
          </button>
        </p>
      )}
      <SubmitRow
        label="Đăng nhập"
        busyLabel="Đang đăng nhập…"
        busy={call.busy}
        slow={call.slow}
        onCancel={call.cancel}
      />
      <div className="links">
        <button type="button" className="link-button" onClick={() => props.onForgot(login)}>
          Quên mật khẩu?
        </button>
        <button type="button" className="link-button" onClick={props.onCreate}>
          Tạo tài khoản <small>(mở trình duyệt)</small>
        </button>
      </div>
      <hr />
      <p className="join">
        Chưa có mã học sinh?{' '}
        <button type="button" className="link-button" onClick={openJoin}>
          Vào lớp bằng mã lớp
        </button>
      </p>
      {joinProblem !== null && <AddressFallback address={joinProblem} />}
    </form>
  );
}

/** Shown when the browser could not be opened: the address to type, with a copy button. */
export function AddressFallback({ address }: { address: string }) {
  const [copied, setCopied] = useState(false);
  if (!address) {
    return <ErrorLine>Chưa kết nối được trang web. ThingBlock vẫn dùng được.</ErrorLine>;
  }
  return (
    <div className="fallback">
      <p>Không mở được trình duyệt. Hãy gõ địa chỉ này vào trình duyệt:</p>
      <p className="address">{address}</p>
      <button
        type="button"
        className="secondary small"
        onClick={() => {
          navigator.clipboard
            ?.writeText(address)
            .then(() => setCopied(true))
            .catch(() => undefined);
        }}
      >
        {copied ? 'Đã sao chép' : 'Sao chép'}
      </button>
    </div>
  );
}

// ---- B2 ---------------------------------------------------------------------------------------

export interface CodeProps extends Remember {
  email: string;
  notice?: string;
  /** Seconds before "Gửi mã mới" may be used, when a code was sent a moment ago. */
  initialWait: number;
  /** Which call sends a new code: the activation code, or the reset code of B3b. */
  resend: () => Promise<ResendResult | void>;
  onDone: (outcome: 'signed_in' | 'sign_in') => void;
  onBack: () => void;
}

export function CodeView(props: CodeProps) {
  const [code, setCode] = useState('');
  const [error, setError] = useState<IdentityError | null>(null);
  const [sent, setSent] = useState(false);
  const call = useCall();
  const resendCall = useCall();
  const wait = useCountdown();
  const { start } = wait;
  useEffect(() => start(props.initialWait), [props.initialWait, start]);

  const submit = async (e: React.FormEvent) => {
    e.preventDefault();
    if (call.busy) return;
    if (code.length !== 6) {
      setError({ code: 'code_short' });
      return;
    }
    setError(null);
    setSent(false);
    const result = await call.run(() => identity.verifyEmail(props.email, code, props.remember));
    if (result.status === 'error') setError(result.error);
    else if (result.status === 'ok') props.onDone(result.value.next);
  };

  const resend = async () => {
    if (wait.left > 0 || resendCall.busy) return;
    setError(null);
    const result = await resendCall.run(props.resend);
    if (result.status === 'error') {
      setError(result.error);
    } else if (result.status === 'ok') {
      setSent(true);
      wait.start(result.value?.nextResendInSec ?? 60);
    }
  };

  const message = error
    ? error.code === 'code_short'
      ? 'Mã gồm 6 ký tự, chữ và số.'
      : codeError(error)
    : null;

  return (
    <form onSubmit={submit} noValidate>
      {props.notice && <Notice>{props.notice}</Notice>}
      <p>
        Email <strong>{props.email}</strong> chưa nhập mã. Hãy nhập mã 6 ký tự trong email để vào.
      </p>
      <p>Mở thư từ Rogo Solutions, tiêu đề "Account Verification Code".</p>
      <CodeField value={code} onChange={setCode} hint={CODE_HINT} />
      <ErrorLine>{message}</ErrorLine>
      {error?.code === 'code_invalid' && (
        <p>
          <button type="button" className="secondary small" onClick={resend} disabled={wait.left > 0}>
            Gửi mã mới
          </button>
        </p>
      )}
      <Notice>{sent ? `Đã gửi mã mới tới ${props.email}. Hãy dùng mã trong thư mới nhất.` : null}</Notice>
      <SubmitRow
        label="Xác nhận"
        busyLabel="Đang xác nhận…"
        busy={call.busy}
        slow={call.slow}
        onCancel={call.cancel}
      />
      <p className="hint">Mã gửi lúc đăng ký chỉ dùng được 15 phút.</p>
      <p>
        {wait.left > 0 ? (
          <span className="hint">Gửi lại mã sau {clock(wait.left)}</span>
        ) : (
          <button type="button" className="secondary" onClick={resend} disabled={resendCall.busy}>
            Gửi mã mới
          </button>
        )}
      </p>
      <NoMailHelp
        email={props.email}
        onEditEmail={props.onBack}
        onResend={resend}
        resendDisabled={wait.left > 0 || resendCall.busy}
        onSignIn={() => props.onDone('sign_in')}
      />
      <p className="links">
        <button type="button" className="link-button" onClick={props.onBack}>
          Quay lại
        </button>
      </p>
    </form>
  );
}

// ---- B3a, B3b ---------------------------------------------------------------------------------

export function ForgotView(props: { initialEmail: string; onSent: (email: string) => void; onBack: () => void }) {
  const [email, setEmail] = useState(props.initialEmail.includes('@') ? props.initialEmail : '');
  const [error, setError] = useState<IdentityError | null>(null);
  const call = useCall();

  const submit = async (e: React.FormEvent) => {
    e.preventDefault();
    if (call.busy) return;
    const trimmed = email.trim();
    if (!trimmed.includes('@')) {
      setError({ code: 'validation' });
      return;
    }
    setError(null);
    const result = await call.run(() => identity.forgot(trimmed));
    if (result.status === 'error') setError(result.error);
    else if (result.status === 'ok') props.onSent(trimmed);
  };

  return (
    <form onSubmit={submit} noValidate>
      <p>Nhập email đã đăng ký. Chúng tôi gửi mã để đặt mật khẩu mới.</p>
      <div className="field">
        <label htmlFor="forgot-email">Email</label>
        <input
          id="forgot-email"
          type="email"
          value={email}
          autoFocus
          autoComplete="email"
          autoCapitalize="none"
          autoCorrect="off"
          spellCheck={false}
          onChange={(e) => setEmail(e.target.value)}
        />
      </div>
      <ErrorLine>{error && forgotError(error)}</ErrorLine>
      <SubmitRow label="Gửi mã" busyLabel="Đang gửi…" busy={call.busy} slow={call.slow} onCancel={call.cancel} />
      <p className="hint">Học sinh: nhờ mentor đặt lại mật khẩu.</p>
      <p className="links">
        <button type="button" className="link-button" onClick={props.onBack}>
          Quay lại đăng nhập
        </button>
      </p>
    </form>
  );
}

export interface ResetProps extends Remember {
  email: string;
  onDone: (outcome: 'signed_in' | 'verify_email' | 'sign_in') => void;
  onEditEmail: () => void;
}

export function ResetView(props: ResetProps) {
  const [code, setCode] = useState('');
  const [password, setPassword] = useState('');
  const [error, setError] = useState<IdentityError | null>(null);
  const [resent, setResent] = useState(false);
  const call = useCall();
  const resendCall = useCall();
  const wait = useCountdown();
  const { start } = wait;
  useEffect(() => start(60), [start]);

  const submit = async (e: React.FormEvent) => {
    e.preventDefault();
    if (call.busy) return;
    if (code.length !== 6) {
      setError({ code: 'code_short' });
      return;
    }
    if (password.length < 6) {
      setError({ code: 'weak_password', rule: 'min_length' });
      return;
    }
    setError(null);
    setResent(false);
    // On an error the new password stays in the box, so a mistyped code does not cost it.
    const result = await call.run(() => identity.reset(props.email, code, password, props.remember));
    if (result.status === 'error') {
      setError(result.error);
    } else if (result.status === 'ok') {
      setPassword('');
      props.onDone(result.value.next);
    }
  };

  const resend = async () => {
    if (wait.left > 0 || resendCall.busy) return;
    setError(null);
    const result = await resendCall.run(() => identity.forgot(props.email));
    if (result.status === 'error') setError(result.error);
    else if (result.status === 'ok') {
      setResent(true);
      wait.start(60);
    }
  };

  const message = error ? (error.code === 'code_short' ? 'Mã gồm 6 ký tự, chữ và số.' : resetError(error)) : null;

  return (
    <form onSubmit={submit} noValidate>
      <p>
        Nếu email <strong>{props.email}</strong> có tài khoản, chúng tôi vừa gửi mã 6 ký tự.{' '}
        <button type="button" className="link-button" onClick={props.onEditEmail}>
          Sửa
        </button>
      </p>
      <CodeField value={code} onChange={setCode} hint={CODE_HINT} />
      <PasswordField label="Mật khẩu mới" value={password} onChange={setPassword} autoComplete="new-password" />
      <ErrorLine>{message}</ErrorLine>
      <Notice>{resent ? `Đã gửi mã mới tới ${props.email}. Hãy dùng mã trong thư mới nhất.` : null}</Notice>
      <SubmitRow
        label="Đặt mật khẩu và đăng nhập"
        busyLabel="Đang đặt mật khẩu…"
        busy={call.busy}
        slow={call.slow}
        onCancel={call.cancel}
      />
      <p>
        {wait.left > 0 ? (
          <span className="hint">Gửi lại mã sau {clock(wait.left)}</span>
        ) : (
          <button type="button" className="secondary" onClick={resend} disabled={resendCall.busy}>
            Gửi lại mã
          </button>
        )}
      </p>
      <NoMailHelp
        email={props.email}
        onEditEmail={props.onEditEmail}
        onResend={resend}
        resendDisabled={wait.left > 0 || resendCall.busy}
      />
    </form>
  );
}

// ---- B4 ---------------------------------------------------------------------------------------

export function ChangePasswordView(
  props: Remember & { onDone: () => void; onExpired: () => void; onCancel: () => void },
) {
  const [password, setPassword] = useState('');
  const [again, setAgain] = useState('');
  const [error, setError] = useState<IdentityError | null>(null);
  const [mismatch, setMismatch] = useState(false);
  const call = useCall();

  const submit = async (e: React.FormEvent) => {
    e.preventDefault();
    if (call.busy) return;
    setError(null);
    setMismatch(false);
    if (password !== again) {
      setMismatch(true);
      return;
    }
    if (password.length < 6) {
      setError({ code: 'weak_password', rule: 'min_length' });
      return;
    }
    const result = await call.run(() => identity.completePasswordChange(password, props.remember));
    if (result.status === 'error') {
      if (result.error.code === 'change_expired') props.onExpired();
      else setError(result.error);
    } else if (result.status === 'ok') {
      setPassword('');
      setAgain('');
      props.onDone();
    }
  };

  return (
    <form onSubmit={submit} noValidate>
      <p>Mật khẩu hiện tại là mật khẩu tạm do mentor cấp. Em đặt mật khẩu mới của riêng em.</p>
      <PasswordField label="Mật khẩu mới" value={password} onChange={setPassword} autoComplete="new-password" />
      <PasswordField label="Nhập lại mật khẩu mới" value={again} onChange={setAgain} autoComplete="new-password" />
      <ErrorLine>{mismatch ? 'Hai mật khẩu chưa giống nhau.' : error && changeError(error)}</ErrorLine>
      <SubmitRow
        label="Lưu mật khẩu mới"
        busyLabel="Đang lưu…"
        busy={call.busy}
        slow={call.slow}
        onCancel={call.cancel}
      />
      <p className="links">
        <button type="button" className="link-button" onClick={props.onCancel}>
          Huỷ
        </button>
      </p>
    </form>
  );
}

// ---- B6 ---------------------------------------------------------------------------------------

export function CreateAccountView(props: { onBack: () => void; onSignIn: () => void }) {
  const [problem, setProblem] = useState<string | null>(null);
  const [opening, setOpening] = useState(false);
  const [opened, setOpened] = useState(false);
  const { onSignIn } = props;

  // Back from the browser: the box goes back to the sign-in.
  useEffect(() => {
    if (!opened) return;
    const back = () => onSignIn();
    window.addEventListener('focus', back, { once: true });
    return () => window.removeEventListener('focus', back);
  }, [opened, onSignIn]);

  const open = async () => {
    setProblem(null);
    setOpening(true);
    try {
      const result = await identity.openWeb('register');
      if (result.opened) setOpened(true);
      else setProblem(result.url);
    } catch {
      setProblem('');
    } finally {
      setOpening(false);
    }
  };

  return (
    <div>
      <p>
        Chúng tôi mở trang tạo tài khoản trong trình duyệt. Tạo xong, quay lại ThingBlock và bấm Đăng nhập.
      </p>
      <div className="submit-row">
        <button type="button" className="primary" autoFocus onClick={open} disabled={opening}>
          Mở trang tạo tài khoản
        </button>
      </div>
      {problem !== null && <AddressFallback address={problem} />}
      <p className="hint">
        Đã tạo xong?{' '}
        <button type="button" className="link-button" onClick={props.onSignIn}>
          Đăng nhập
        </button>
      </p>
      <p className="links">
        <button type="button" className="link-button" onClick={props.onBack}>
          Quay lại
        </button>
      </p>
    </div>
  );
}

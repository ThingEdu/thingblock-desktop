// The views of the sign-in card: sign in, forgotten password, new password, the code from the mail
// and the temporary student password. Each is the inside of the card; `SignInPanel` switches them.
import { forwardRef, useEffect, useRef, useState, type ComponentProps, type ReactNode } from 'react';

import { t, useLang } from '../i18n';
import { Button, CodeField, FieldError, Form, LinkButton, PasswordField, TextField } from '../ui';
import { identity, type IdentityError, type ResendResult } from './identity';
import { changeError, codeError, forgotError, loginError, resetError } from './strings';
import { clock, useCall, useCountdown } from './useCall';

/** Id of the email box. */
export const LOGIN_INPUT_ID = 'home-login-id';

export function Note({ children, status }: { children?: ReactNode; status?: boolean }) {
  if (!children) return null;
  return (
    <p className="te-note" role={status ? 'status' : undefined}>
      {children}
    </p>
  );
}

/** A password box with the "Hiện / Ẩn" button in the chosen language. */
const Password = forwardRef<HTMLInputElement, Omit<ComponentProps<typeof PasswordField>, 'showLabel' | 'hideLabel'>>(
  function Password(props, ref) {
    return <PasswordField {...props} ref={ref} showLabel={t('login.show')} hideLabel={t('login.hide')} />;
  },
);

/** The main button of a view: "Đang …" while sending, and "Huỷ" after five seconds. */
function Submit({
  label,
  busyLabel,
  call,
  disabled,
}: {
  label: string;
  busyLabel: string;
  call: ReturnType<typeof useCall>;
  disabled?: boolean;
}) {
  return (
    <>
      <Button type="submit" arrow disabled={call.busy || disabled}>
        {call.busy ? busyLabel : label}
      </Button>
      {call.busy && call.slow && <LinkButton onPress={call.cancel}>{t('login.cancel')}</LinkButton>}
    </>
  );
}

// ---- B1 ---------------------------------------------------------------------------------------

export interface LoginProps {
  initialLogin: string;
  /** No network and nobody signed in on this computer: signing in cannot work yet. */
  offline?: boolean;
  notice?: ReactNode;
  onSignedIn: () => void;
  onNeedCode: (email: string) => void;
  onPasswordChange: (login: string) => void;
  onForgot: (email: string) => void;
  /** "Tạo tài khoản" opened the browser. */
  onBrowserOpened: () => void;
}

export function LoginView(props: LoginProps) {
  useLang();
  const [login, setLogin] = useState(props.initialLogin);
  const [password, setPassword] = useState('');
  const [error, setError] = useState<IdentityError | null>(null);
  // The address of the web page, when the browser could not be opened.
  const [address, setAddress] = useState<string | null>(null);
  const [missing, setMissing] = useState<'login' | 'password' | null>(null);
  const loginBox = useRef<HTMLInputElement>(null);
  const passwordBox = useRef<HTMLInputElement>(null);
  const call = useCall();

  const submit = async () => {
    if (call.busy || props.offline) return;
    if (!login.trim() || !password) {
      // Say which box is empty and put the cursor there.
      const which = login.trim() ? 'password' : 'login';
      setMissing(which);
      (which === 'login' ? loginBox : passwordBox).current?.focus();
      return;
    }
    setMissing(null);
    setError(null);
    const sent = password;
    // The password leaves the screen's state as soon as it is sent.
    setPassword('');
    const result = await call.run(() => identity.login(login, sent));
    if (result.status === 'error') {
      setError(result.error);
    } else if (result.status === 'ok') {
      const outcome = result.value;
      if (outcome.next === 'signed_in') props.onSignedIn();
      else if (outcome.next === 'need_code') props.onNeedCode(outcome.email);
      else props.onPasswordChange(login.trim());
    }
  };

  const create = async () => {
    setAddress(null);
    try {
      const result = await identity.openWeb('register');
      if (result.opened) props.onBrowserOpened();
      else setAddress(result.url);
    } catch {
      setAddress('');
    }
  };

  const passwordProblem =
    missing === 'password' ? t('login.missingPassword') : error ? loginError(error, login.includes('@')) : undefined;

  return (
    <Form onSubmit={() => void submit()}>
      <Note status>{props.notice}</Note>
      <TextField
        id={LOGIN_INPUT_ID}
        ref={loginBox}
        label={t('login.email')}
        value={login}
        autoFocus={!props.initialLogin}
        autoComplete="username"
        error={missing === 'login' ? t('login.missingEmail') : undefined}
        onChange={(value) => {
          setLogin(value);
          setMissing(null);
        }}
      />
      <Password
        ref={passwordBox}
        label={t('login.password')}
        value={password}
        autoComplete="current-password"
        autoFocus={props.initialLogin !== ''}
        error={passwordProblem}
        onChange={(value) => {
          setPassword(value);
          setMissing(null);
        }}
      />
      <LinkButton className="te-forgot" onPress={() => props.onForgot(login)}>
        {t('login.forgot')}
      </LinkButton>
      {props.offline && (
        <p className="te-field-error" role="status">
          {t('login.firstOffline')}
        </p>
      )}
      <Submit label={t('login.submit')} busyLabel={t('login.submitting')} call={call} disabled={props.offline} />
      <LinkButton external onPress={create}>
        {t('login.create')}
      </LinkButton>
      {address !== null && <AddressFallback address={address} />}
    </Form>
  );
}

/** Shown when the browser could not be opened: the address to type, with a copy button. */
export function AddressFallback({ address }: { address: string }) {
  const [copied, setCopied] = useState(false);
  if (!address) return <FieldError>{t('web.unreachable')}</FieldError>;
  return (
    <div className="te-fallback">
      <p>{t('web.manual')}</p>
      <p className="te-address">{address}</p>
      <LinkButton
        onPress={() => {
          navigator.clipboard
            ?.writeText(address)
            .then(() => setCopied(true))
            .catch(() => undefined);
        }}
      >
        {t(copied ? 'web.copied' : 'web.copy')}
      </LinkButton>
    </div>
  );
}

// ---- B2 ---------------------------------------------------------------------------------------

export interface CodeProps {
  email: string;
  notice?: ReactNode;
  /** Seconds before a new code may be asked for, when one was sent a moment ago. */
  initialWait: number;
  resend: () => Promise<ResendResult | void>;
  onDone: (outcome: 'signed_in' | 'sign_in') => void;
  onEditEmail: () => void;
}

export function CodeView(props: CodeProps) {
  useLang();
  const [code, setCode] = useState('');
  const [error, setError] = useState<IdentityError | null>(null);
  const [sent, setSent] = useState(false);
  const call = useCall();
  const resendCall = useCall();
  const wait = useCountdown();
  const { start } = wait;
  useEffect(() => start(props.initialWait), [props.initialWait, start]);

  const submit = async () => {
    if (call.busy) return;
    if (code.length !== 6) {
      setError({ code: 'code_short' });
      return;
    }
    setError(null);
    setSent(false);
    const result = await call.run(() => identity.verifyEmail(props.email, code));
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
  const resendOff = wait.left > 0 || resendCall.busy;

  return (
    // The longest step: drawn tighter so it fits the smallest window.
    <div className="te-tight">
      <Form onSubmit={() => void submit()}>
        <Note status>{props.notice}</Note>
        <Note>{t('code.lead', { email: props.email })}</Note>
        <Note>{t('code.mail')}</Note>
        <CodeField label={t('code.label')} value={code} onChange={setCode} autoFocus error={error ? codeError(error) : undefined} />
        <Note>{t('code.hint')}</Note>
        <Note status>{sent ? t('code.sentTo', { email: props.email }) : null}</Note>
        <Submit label={t('code.submit')} busyLabel={t('code.submitting')} call={call} />
        <LinkButton disabled={resendOff} onPress={() => void resend()}>
          {wait.left > 0 ? t('code.resendIn', { time: clock(wait.left) }) : t('code.new')}
        </LinkButton>
        <Note>{t('code.lifetime')}</Note>
        <details className="te-help">
          <summary>{t('help.title')}</summary>
          <ol>
            <li>{t('help.wait')}</li>
            <li>{t('help.spam')}</li>
            <li>
              {t('help.check')} <strong>{props.email}</strong>{' '}
              <button type="button" className="te-inline-link" onClick={props.onEditEmail}>
                {t('help.edit')}
              </button>
            </li>
            <li>
              {t('help.still')}{' '}
              <button type="button" className="te-inline-link" onClick={() => void resend()} disabled={resendOff}>
                {t('code.new')}
              </button>
            </li>
            <li>{t('help.blocked')}</li>
            <li>{t('help.contact')}</li>
            <li>
              {t('help.entered')}{' '}
              <button type="button" className="te-inline-link" onClick={() => props.onDone('sign_in')}>
                {t('login.submit')}
              </button>
            </li>
          </ol>
        </details>
      </Form>
    </div>
  );
}

// ---- B3a, B3b ---------------------------------------------------------------------------------

export function ForgotView(props: { initialEmail: string; onSent: (email: string) => void }) {
  useLang();
  const [email, setEmail] = useState(props.initialEmail.includes('@') ? props.initialEmail : '');
  const [error, setError] = useState<IdentityError | null>(null);
  const call = useCall();
  // A student has an ID, not an email, and gets no code by mail. The ID may have been typed in the
  // sign-in box (not carried into this one) or here.
  const typed = (email || props.initialEmail).trim();
  const student = typed !== '' && !typed.includes('@');

  const submit = async () => {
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
    <Form onSubmit={() => void submit()}>
      <TextField
        label={t('forgot.email')}
        icon="mail"
        type="email"
        placeholder={t('forgot.placeholder')}
        value={email}
        autoFocus
        autoComplete="email"
        error={error ? forgotError(error) : undefined}
        onChange={setEmail}
      />
      <Note status>{student ? t('forgot.student') : null}</Note>
      <Submit label={t('forgot.send')} busyLabel={t('forgot.sending')} call={call} />
    </Form>
  );
}

export interface ResetProps {
  email: string;
  onDone: (outcome: 'signed_in' | 'verify_email' | 'sign_in') => void;
  onCodeSent: () => void;
}

export function ResetView(props: ResetProps) {
  useLang();
  const [code, setCode] = useState('');
  const [password, setPassword] = useState('');
  const [error, setError] = useState<IdentityError | null>(null);
  const call = useCall();
  const resendCall = useCall();
  const wait = useCountdown();
  const { start } = wait;
  useEffect(() => start(60), [start]);

  const submit = async () => {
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
    // On an error the new password stays in the box, so a mistyped code does not cost it.
    const result = await call.run(() => identity.reset(props.email, code, password));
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
      props.onCodeSent();
      wait.start(60);
    }
  };

  // Each refusal is said under the box it is about.
  const aboutCode = error?.code === 'code_short' || error?.code === 'code_invalid';

  return (
    <Form onSubmit={() => void submit()}>
      <CodeField
        label={t('reset.code')}
        labelHidden
        value={code}
        onChange={setCode}
        autoFocus
        error={error && aboutCode ? resetError(error) : undefined}
      />
      <Password
        label={t('reset.password')}
        icon="lock"
        placeholder={t('reset.passwordHint')}
        value={password}
        autoComplete="new-password"
        error={error && !aboutCode ? resetError(error) : undefined}
        onChange={setPassword}
      />
      <Submit label={t('reset.submit')} busyLabel={t('reset.submitting')} call={call} />
      <LinkButton disabled={wait.left > 0 || resendCall.busy} onPress={() => void resend()}>
        {wait.left > 0 ? t('code.resendIn', { time: clock(wait.left) }) : t('reset.resend')}
      </LinkButton>
    </Form>
  );
}

// ---- B4 ---------------------------------------------------------------------------------------

export function ChangePasswordView(props: { onDone: () => void; onExpired: () => void }) {
  useLang();
  const [password, setPassword] = useState('');
  const [again, setAgain] = useState('');
  const [error, setError] = useState<IdentityError | null>(null);
  const [mismatch, setMismatch] = useState(false);
  const call = useCall();

  const submit = async () => {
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
    const result = await call.run(() => identity.completePasswordChange(password));
    if (result.status === 'error') {
      if (result.error.code === 'change_expired') props.onExpired();
      else setError(result.error);
    } else if (result.status === 'ok') {
      setPassword('');
      setAgain('');
      props.onDone();
    }
  };

  const problem = mismatch ? t('change.mismatch') : error ? changeError(error) : undefined;

  return (
    <Form onSubmit={() => void submit()}>
      <Note>{t('change.lead')}</Note>
      <Password label={t('change.password')} value={password} onChange={setPassword} autoComplete="new-password" autoFocus />
      <Password label={t('change.again')} value={again} onChange={setAgain} autoComplete="new-password" error={problem} />
      <Submit label={t('change.submit')} busyLabel={t('change.submitting')} call={call} />
    </Form>
  );
}

import { t, useLang, type Key } from '../i18n';
import { FieldError, SignInCard, useEscape } from '../ui';
import { identity } from './identity';
import { ChangePasswordView, CodeView, ForgotView, LoginView, ResetView } from './views';

/** What the sign-in card shows. Notices are keys, so they follow the language. */
export type CardView =
  | { name: 'login'; login?: string; notice?: Key }
  | { name: 'code'; email: string; initialWait: number; changed?: boolean }
  | { name: 'forgot'; email: string }
  | { name: 'reset'; email: string }
  | { name: 'change'; login: string };

interface Props {
  view: CardView;
  onView: (view: CardView) => void;
  /** The email of a session that ran out, to fill in. */
  expiredEmail?: string;
  /** The account was switched off while signed in. */
  disabled?: boolean;
  /** No network, so a first sign-in cannot work. */
  offline?: boolean;
  toast: (text: string) => void;
}

/** The white half: sign in, and the steps around it, in place (no boxes on top). */
export function SignInPanel({ view, onView, expiredEmail = '', disabled, offline, toast }: Props) {
  useLang();
  const toLogin = (login: string, notice?: Key) => onView({ name: 'login', login, notice });
  const back =
    view.name === 'login'
      ? null
      : view.name === 'reset'
        ? () => onView({ name: 'forgot', email: view.email })
        : () => toLogin(view.name === 'change' ? view.login : view.email);
  useEscape(back);

  const title =
    view.name === 'forgot'
      ? t('forgot.title')
      : view.name === 'reset'
        ? t('reset.title')
        : view.name === 'code'
          ? t('code.title')
          : view.name === 'change'
            ? t('change.title')
            : t('login.submit');

  let body;
  switch (view.name) {
    case 'login': {
      const initial = view.login ?? expiredEmail;
      body = (
        <>
          {disabled && <FieldError>{t('session.disabled')}</FieldError>}
          <LoginView
            // A new email to start from (the session ran out) means a fresh form.
            key={initial === expiredEmail ? `expired:${expiredEmail}` : 'login'}
            initialLogin={initial}
            offline={offline}
            notice={view.notice ? t(view.notice) : undefined}
            onSignedIn={() => undefined}
            onNeedCode={(email) => onView({ name: 'code', email, initialWait: 0 })}
            onPasswordChange={(login) => onView({ name: 'change', login })}
            onForgot={(email) => onView({ name: 'forgot', email })}
            onBrowserOpened={() => toast(t('toast.browserOpened'))}
          />
        </>
      );
      break;
    }
    case 'code':
      body = (
        <CodeView
          key={view.email}
          email={view.email}
          notice={view.changed ? t('notice.oneMoreStep', { email: view.email }) : undefined}
          initialWait={view.initialWait}
          resend={() => identity.resendCode(view.email)}
          onDone={(outcome) => {
            if (outcome === 'sign_in') toLogin(view.email, 'notice.emailHasCode');
          }}
          onEditEmail={() => toLogin(view.email)}
        />
      );
      break;
    case 'forgot':
      body = <ForgotView initialEmail={view.email} onSent={(email) => onView({ name: 'reset', email })} />;
      break;
    case 'reset':
      body = (
        <ResetView
          key={view.email}
          email={view.email}
          onCodeSent={() => toast(t('toast.codeSent'))}
          onDone={(outcome) => {
            toast(t('toast.passwordChanged'));
            if (outcome === 'verify_email')
              onView({ name: 'code', email: view.email, initialWait: 60, changed: true });
            else if (outcome === 'sign_in') toLogin(view.email);
          }}
        />
      );
      break;
    case 'change':
      body = (
        <ChangePasswordView onDone={() => undefined} onExpired={() => toLogin(view.login, 'notice.changeExpired')} />
      );
      break;
  }

  return (
    <SignInCard
      title={title}
      backLabel={t('common.back')}
      onBack={back ?? undefined}
      sub={view.name === 'reset' ? view.email : view.name === 'login' ? t('login.account') : undefined}
    >
      {body}
    </SignInCard>
  );
}

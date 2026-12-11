import { useCallback, useState } from 'react';

import { Dialog } from './Dialog';
import { identity } from './identity';
import {
  ChangePasswordView,
  CodeView,
  CreateAccountView,
  ForgotView,
  LoginView,
  ResetView,
} from './views';

type View =
  | { name: 'login'; login: string; notice?: string }
  | { name: 'code'; email: string; initialWait: number; notice?: string }
  | { name: 'forgot'; email: string }
  | { name: 'reset'; email: string }
  | { name: 'change' }
  | { name: 'create' };

const TITLES: Record<View['name'], string> = {
  login: 'Đăng nhập',
  code: 'Nhập mã trong email',
  forgot: 'Quên mật khẩu?',
  reset: 'Đặt mật khẩu mới',
  change: 'Đặt mật khẩu mới',
  create: 'Tạo tài khoản trên trang web',
};

interface Props {
  /** Email or login to fill in (a remembered person whose session ran out). */
  initialLogin?: string;
  /** Which screen to start on (the home box hands over to the others). */
  initialView?: 'login' | 'code' | 'forgot' | 'change' | 'create';
  onClose: () => void;
  /** Called once the person is signed in; the dialog is closed by the caller. */
  onSignedIn: (login: string) => void;
}

/** B1–B4 and B6: every screen of the sign-in, inside one dialog over the home screen. */
export function AuthDialog({ initialLogin = '', initialView = 'login', onClose, onSignedIn }: Props) {
  const [view, setView] = useState<View>(() => {
    switch (initialView) {
      case 'code':
        return { name: 'code', email: initialLogin, initialWait: 0 };
      case 'forgot':
        return { name: 'forgot', email: initialLogin };
      case 'change':
        return { name: 'change' };
      case 'create':
        return { name: 'create' };
      default:
        return { name: 'login', login: initialLogin };
    }
  });
  // The typed email survives moving between screens.
  const [login, setLogin] = useState(initialLogin);

  const signedIn = useCallback(
    (typed: string) => {
      onSignedIn(typed);
    },
    [onSignedIn],
  );

  const toLogin = (typed: string, notice?: string) => {
    setLogin(typed);
    setView({ name: 'login', login: typed, notice });
  };

  let body: React.ReactNode;
  switch (view.name) {
    case 'login':
      body = (
        <LoginView
          key="login"
          initialLogin={view.login}
          notice={view.notice}
          onSignedIn={signedIn}
          onNeedCode={(email) => {
            setLogin(email);
            setView({ name: 'code', email, initialWait: 0 });
          }}
          onPasswordChange={(typed) => {
            setLogin(typed);
            setView({ name: 'change' });
          }}
          onForgot={(typed) => setView({ name: 'forgot', email: typed })}
          onCreate={() => setView({ name: 'create' })}
        />
      );
      break;
    case 'code':
      body = (
        <CodeView
          key={`code-${view.email}`}
          email={view.email}
          notice={view.notice}
          initialWait={view.initialWait}
          resend={() => identity.resendCode(view.email)}
          onDone={(outcome) =>
            outcome === 'signed_in'
              ? signedIn(view.email)
              : toLogin(view.email, 'Email đã nhập mã. Đăng nhập bằng mật khẩu của bạn.')
          }
          onBack={() => toLogin(view.email)}
        />
      );
      break;
    case 'forgot':
      body = (
        <ForgotView
          key="forgot"
          initialEmail={view.email}
          onSent={(email) => {
            setLogin(email);
            setView({ name: 'reset', email });
          }}
          onBack={() => toLogin(view.email)}
        />
      );
      break;
    case 'reset':
      body = (
        <ResetView
          key={`reset-${view.email}`}
          email={view.email}
          onEditEmail={() => setView({ name: 'forgot', email: view.email })}
          onDone={(outcome) => {
            if (outcome === 'signed_in') signedIn(view.email);
            else if (outcome === 'verify_email')
              setView({
                name: 'code',
                email: view.email,
                initialWait: 60,
                notice: `Mật khẩu đã đổi. Còn một bước: nhập mã chúng tôi vừa gửi tới ${view.email}.`,
              });
            else toLogin(view.email, 'Mật khẩu đã đổi. Đăng nhập bằng mật khẩu mới.');
          }}
        />
      );
      break;
    case 'change':
      body = (
        <ChangePasswordView
          key="change"
          onDone={() => signedIn(login)}
          onExpired={() => toLogin(login, 'Đã quá 10 phút. Đăng nhập lại bằng mật khẩu tạm.')}
          onCancel={() => toLogin(login)}
        />
      );
      break;
    case 'create':
      body = (
        <CreateAccountView
          key="create"
          onBack={() => toLogin(login)}
          onSignIn={() => toLogin(login)}
        />
      );
      break;
  }

  return (
    <Dialog title={TITLES[view.name]} onClose={onClose}>
      {body}
    </Dialog>
  );
}

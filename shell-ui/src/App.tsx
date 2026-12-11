import { useCallback, useEffect, useRef, useState } from 'react';

import { AccountTile, SessionStrip } from './account/AccountTile';
import { AuthDialog } from './account/AuthDialog';
import { identity, type NotebookResult } from './account/identity';
import { useEditorOpen, useIdentity } from './account/useIdentity';
import { LoginView } from './account/views';
import { openEditor } from './host';

type Dest = 'notebook';

/** What to tell the person after the Notebook tile was pressed. */
function notebookNotice(result: NotebookResult): string | null {
  if (result.opened !== 'none') {
    const tail =
      result.notice === 'rate_limited'
        ? ` Thử lại sau ${Math.max(1, result.retryAfterSec ?? 60)} giây.`
        : '';
    return `Đã mở trình duyệt. Làm xong thì quay lại đây.${tail}`;
  }
  if (result.notice === 'browser') return 'Không mở được trình duyệt.';
  if (result.notice === 'not_configured') return 'Chưa kết nối được Sổ tay.';
  return null;
}

export function App() {
  const [error, setError] = useState<string | null>(null);
  const identityState = useIdentity();
  const editorOpen = useEditorOpen();
  const [dialog, setDialog] = useState<null | 'code' | 'forgot' | 'change' | 'create'>(null);
  const [dialogLogin, setDialogLogin] = useState('');
  const [stripDismissed, setStripDismissed] = useState(false);
  const [signedOut, setSignedOut] = useState(false);
  const [hint, setHint] = useState(false);
  const [busyNotebook, setBusyNotebook] = useState(false);
  const [notice, setNotice] = useState<string | null>(null);
  // A tile pressed as a guest runs once, right after the sign-in.
  const pending = useRef<Dest | null>(null);
  const box = useRef<HTMLDivElement>(null);

  const signedIn = identityState.state === 'signed_in' || identityState.state === 'offline';

  const runNotebook = useCallback(async () => {
    if (busyNotebook) return;
    setBusyNotebook(true);
    setNotice(null);
    try {
      setNotice(notebookNotice(await identity.openNotebook()));
    } catch {
      setNotice('Không mở được Sổ tay. Hãy thử lại.');
    } finally {
      // The server allows 10 hand-offs per 15 minutes: no double presses.
      setTimeout(() => setBusyNotebook(false), 3000);
    }
  }, [busyNotebook]);

  useEffect(() => {
    if (identityState.state === 'expired') setStripDismissed(false);
    if (identityState.state === 'signed_in') {
      setDialog(null);
      setHint(false);
      if (pending.current === 'notebook') {
        pending.current = null;
        void runNotebook();
      }
    }
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [identityState.state]);

  useEffect(() => {
    if (!signedOut) return;
    const id = setTimeout(() => setSignedOut(false), 4000);
    return () => clearTimeout(id);
  }, [signedOut]);

  const openThingBlock = async () => {
    setError(null);
    try {
      await openEditor();
    } catch {
      setError('Không mở được cửa sổ lập trình. Hãy thử lại.');
    }
  };

  const pressNotebook = () => {
    if (!signedIn) {
      pending.current = 'notebook';
      setHint(true);
      document.getElementById('home-login-id')?.focus();
      return;
    }
    void runNotebook();
  };

  const showStrip = identityState.state === 'expired' && !stripDismissed;
  const background = dialog ? { 'aria-hidden': true, inert: '' } : {};

  return (
    <div className="home">
      <div className="home-body" {...background}>
        {showStrip && (
          <SessionStrip
            state={identityState}
            onSignIn={() => document.getElementById('home-login-id')?.focus()}
            onDismiss={() => setStripDismissed(true)}
          />
        )}
        {identityState.state === 'offline' && (
          <p className="strip" role="status">
            Ngoại tuyến
          </p>
        )}
        {signedOut && (
          <p className="toast" role="status">
            Đã đăng xuất khỏi ThingEdu trên máy này.
          </p>
        )}
        <main className="home-main two-col">
          <div>
            {error && (
              <p className="home-error" role="alert">
                {error}
              </p>
            )}
            <ul className="tiles">
              <li>
                <button type="button" className="tile" onClick={openThingBlock}>
                  <span className="tile-label">ThingBlock</span>
                </button>
              </li>
              <li>
                <button
                  type="button"
                  className="tile"
                  disabled={busyNotebook}
                  aria-label={signedIn ? undefined : 'Sổ tay, cần đăng nhập'}
                  onClick={pressNotebook}
                >
                  <span className="tile-label">
                    Sổ tay
                    {!signedIn && (
                      <span aria-hidden="true"> 🔒</span>
                    )}
                  </span>
                </button>
              </li>
            </ul>
            {notice && (
              <p className="toast" role="status">
                {notice}
              </p>
            )}
          </div>
          <div className={`signin-box${hint ? ' flash' : ''}`} ref={box}>
            {signedIn ? (
              <AccountTile
                state={identityState}
                editorOpen={editorOpen}
                onSignIn={() => undefined}
                onSignedOut={() => {
                  pending.current = null;
                  setNotice(null);
                  setSignedOut(true);
                }}
              />
            ) : (
              <>
                {hint && (
                  <p className="hint" role="status">
                    Đăng nhập để dùng
                  </p>
                )}
                <LoginView
                  key="home-login"
                  inputId="home-login-id"
                  initialLogin=""
                  onSignedIn={() => undefined}
                  onNeedCode={(email) => {
                    setDialogLogin(email);
                    setDialog('code');
                  }}
                  onPasswordChange={(login) => {
                    setDialogLogin(login);
                    setDialog('change');
                  }}
                  onForgot={(email) => {
                    setDialogLogin(email);
                    setDialog('forgot');
                  }}
                  onCreate={() => setDialog('create')}
                />
              </>
            )}
          </div>
        </main>
      </div>
      {dialog && (
        <AuthDialog
          initialView={dialog}
          initialLogin={dialogLogin}
          onClose={() => setDialog(null)}
          onSignedIn={() => setDialog(null)}
        />
      )}
    </div>
  );
}

import { useCallback, useEffect, useRef, useState } from 'react';

import { AccountTile, SessionStrip } from './account/AccountTile';
import { AuthDialog } from './account/AuthDialog';
import { identity, type NotebookResult } from './account/identity';
import { useEditorOpen, useIdentity } from './account/useIdentity';
import { LoginView } from './account/views';
import { setLang, t, useLang, type Lang } from './i18n';
import { openEditor } from './host';
import { visibleTiles, type Capabilities } from './tiles';

type Dest = 'notebook';

/** What to tell the person after the Notebook tile was pressed. */
function notebookNotice(result: NotebookResult): string | null {
  if (result.opened !== 'none') {
    const tail =
      result.notice === 'rate_limited'
        ? ` ${t('home.notebook.retryAfter', { n: Math.max(1, result.retryAfterSec ?? 60) })}`
        : '';
    return `${t('home.notebook.opened')}${tail}`;
  }
  if (result.notice === 'browser') return t('home.notebook.noBrowser');
  if (result.notice === 'not_configured') return t('home.notebook.notConfigured');
  return null;
}

export function App() {
  const lang = useLang();
  const [error, setError] = useState<string | null>(null);
  const identityState = useIdentity();
  const editorOpen = useEditorOpen();
  const [dialog, setDialog] = useState<null | 'code' | 'forgot' | 'change' | 'create'>(null);
  const [dialogLogin, setDialogLogin] = useState('');
  const [stripDismissed, setStripDismissed] = useState(false);
  const [signedOut, setSignedOut] = useState(false);
  const [hint, setHint] = useState(false);
  const [busyNotebook, setBusyNotebook] = useState(false);
  // Until the shell answers, only the tile that always works.
  const [caps, setCaps] = useState<Capabilities>({ devices: false, notebook: false });
  useEffect(() => {
    identity
      .capabilities()
      .then((c) => c && setCaps(c))
      .catch(() => undefined);
  }, []);
  const tiles = visibleTiles(caps, identityState);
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
      setNotice(t('home.notebook.failed'));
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
      setError(t('home.editorFailed'));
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
        <div className="lang-bar">
          <label className="visually-hidden" htmlFor="lang-select">
            {t('home.lang.label')}
          </label>
          <select
            id="lang-select"
            value={lang}
            onChange={(e) => setLang(e.target.value as Lang)}
          >
            <option value="vi">Tiếng Việt</option>
            <option value="en">English</option>
          </select>
        </div>
        {showStrip && (
          <SessionStrip
            state={identityState}
            onSignIn={() => document.getElementById('home-login-id')?.focus()}
            onDismiss={() => setStripDismissed(true)}
          />
        )}
        {identityState.state === 'offline' && (
          <p className="strip" role="status">
            {t('home.strip.offline')}
          </p>
        )}
        {signedOut && (
          <p className="toast" role="status">
            {t('home.signedOut')}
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
                  <span className="tile-label">{t('home.tile.thingblock')}</span>
                </button>
              </li>
              {tiles.includes('notebook') && (
              <li>
                <button
                  type="button"
                  className="tile"
                  disabled={busyNotebook}
                  aria-label={signedIn ? undefined : `${t('home.tile.notebook')}, ${t('home.tile.lock')}`}
                  onClick={pressNotebook}
                >
                  <span className="tile-label">
                    {t('home.tile.notebook')}
                    {!signedIn && (
                      <span aria-hidden="true"> 🔒</span>
                    )}
                  </span>
                </button>
              </li>
              )}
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
                    {t('login.hint')}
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

import { useState } from 'react';

import { t, useLang } from '../i18n';
import { Dialog } from './Dialog';
import { identity, type IdentityState } from './identity';
import { useCall } from './useCall';

interface Props {
  state: IdentityState;
  editorOpen: boolean;
  onSignIn: () => void;
  /** After a sign-out the home screen says so for a few seconds. */
  onSignedOut: () => void;
}

/** The account corner of the home screen: who is using ThingBlock, and the one place to sign in or out. */
export function AccountTile({ state, editorOpen, onSignIn, onSignedOut }: Props) {
  useLang();
  const [confirming, setConfirming] = useState(false);
  const call = useCall();
  const named = state.state === 'signed_in' || state.state === 'offline';
  const name = state.displayName?.trim() || (state.kind === 'student' ? t('account.student') : t('account.you'));

  const signOut = async () => {
    if (editorOpen) {
      setConfirming(true);
      return;
    }
    await identity.logout();
    onSignedOut();
  };

  const confirmSignOut = async () => {
    const result = await call.run(() => identity.closeEditorForSignOut());
    setConfirming(false);
    if (result.status === 'ok' && result.value) {
      await identity.logout();
      onSignedOut();
    }
    // Otherwise the person kept the programming window at its question: still signed in.
  };

  if (!named) {
    return (
      <div className="account" role="group" aria-label={t('account.label')}>
        <button type="button" className="primary compact" onClick={onSignIn}>
          {t('login.submit')}
        </button>
      </div>
    );
  }

  const offline = state.state === 'offline';
  return (
    <div className="account signed" role="group" aria-label={t('account.label')}>
      <span className="avatar" aria-hidden="true">
        {Array.from(name)[0]?.toUpperCase()}
      </span>
      <span className="account-name">
        {name}
        {offline && ` · ${t('home.strip.offline')}`}
      </span>
      <button type="button" className="secondary" onClick={signOut}>
        {t('account.logout')}
      </button>
      {!state.remembered && state.state === 'signed_in' && (
        <p className="hint">{t('account.keychainDenied')}</p>
      )}
      {confirming && (
        <Dialog title={t('account.logoutConfirm.title')} onClose={() => setConfirming(false)}>
          <p>{t('account.logoutConfirm.body')}</p>
          <div className="submit-row">
            <button type="button" className="primary" autoFocus disabled={call.busy} onClick={confirmSignOut}>
              {t('account.logout')}
            </button>
            <button type="button" className="secondary" onClick={() => setConfirming(false)}>
              {t('login.cancel')}
            </button>
          </div>
        </Dialog>
      )}
    </div>
  );
}

/** The strip under the title bar when the session ran out (not the person's doing). */
export function SessionStrip({
  state,
  onSignIn,
  onDismiss,
}: {
  state: IdentityState;
  onSignIn: () => void;
  onDismiss: () => void;
}) {
  useLang();
  const disabled = state.reason === 'disabled';
  return (
    <div className="strip" role="status">
      <span>{disabled ? t('home.strip.disabled') : t('home.strip.expired')}</span>
      {!disabled && (
        <button type="button" className="primary compact" onClick={onSignIn}>
          {t('home.strip.signIn')}
        </button>
      )}
      <button type="button" className="close" aria-label={t('common.close')} onClick={onDismiss}>
        ×
      </button>
    </div>
  );
}

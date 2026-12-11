import { useState } from 'react';

import { Dialog } from './Dialog';
import { identity, type IdentityState } from './identity';
import { DISABLED_STRIP, EXPIRED_STRIP } from './strings';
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
  const [confirming, setConfirming] = useState(false);
  const call = useCall();
  const named = state.state === 'signed_in' || state.state === 'offline';
  const name = state.displayName?.trim() || (state.kind === 'student' ? 'Học sinh' : 'Bạn');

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
      <div className="account" role="group" aria-label="Tài khoản">
        <span className="account-name">Khách</span>
        <button type="button" className="primary compact" onClick={onSignIn}>
          Đăng nhập
        </button>
      </div>
    );
  }

  const offline = state.state === 'offline';
  return (
    <div className="account signed" role="group" aria-label="Tài khoản">
      <span className="avatar" aria-hidden="true">
        {Array.from(name)[0]?.toUpperCase()}
      </span>
      <span className="account-name">
        {name}
        {offline && ' · Ngoại tuyến'}
      </span>
      <button type="button" className="secondary" onClick={signOut}>
        Đăng xuất
      </button>
      {confirming && (
        <Dialog title="Đăng xuất?" onClose={() => setConfirming(false)}>
          <p>Cửa sổ lập trình sẽ đóng. Bạn sẽ được hỏi có lưu dự án không.</p>
          <div className="submit-row">
            <button type="button" className="primary" autoFocus disabled={call.busy} onClick={confirmSignOut}>
              Đăng xuất
            </button>
            <button type="button" className="secondary" onClick={() => setConfirming(false)}>
              Huỷ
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
  const disabled = state.reason === 'disabled';
  return (
    <div className="strip" role="status">
      <span>{disabled ? DISABLED_STRIP : EXPIRED_STRIP}</span>
      {!disabled && (
        <button type="button" className="primary compact" onClick={onSignIn}>
          Đăng nhập lại
        </button>
      )}
      <button type="button" className="close" aria-label="Đóng" onClick={onDismiss}>
        ×
      </button>
    </div>
  );
}

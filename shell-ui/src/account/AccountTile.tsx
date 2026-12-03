import { useEffect, useRef, useState } from 'react';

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
  const [menuOpen, setMenuOpen] = useState(false);
  const [confirming, setConfirming] = useState(false);
  const menuRef = useRef<HTMLDivElement>(null);
  const call = useCall();
  const named = state.state === 'signed_in' || state.state === 'offline';
  const name = state.displayName?.trim() || (state.kind === 'student' ? 'Học sinh' : 'Bạn');

  useEffect(() => {
    if (!menuOpen) return;
    const onDown = (e: MouseEvent) => {
      if (!menuRef.current?.contains(e.target as Node)) setMenuOpen(false);
    };
    const onKey = (e: KeyboardEvent) => e.key === 'Escape' && setMenuOpen(false);
    document.addEventListener('mousedown', onDown);
    document.addEventListener('keydown', onKey);
    return () => {
      document.removeEventListener('mousedown', onDown);
      document.removeEventListener('keydown', onKey);
    };
  }, [menuOpen]);

  const signOut = async () => {
    setMenuOpen(false);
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
    <div className="account" role="group" aria-label="Tài khoản" ref={menuRef}>
      <button
        type="button"
        className="account-button"
        aria-haspopup="menu"
        aria-expanded={menuOpen}
        title={offline ? 'Chưa có mạng. ThingBlock vẫn dùng được.' : undefined}
        onClick={() => setMenuOpen((open) => !open)}
      >
        <span className="avatar" aria-hidden="true">
          {Array.from(name)[0]?.toUpperCase()}
        </span>
        <span className="account-name">
          {name}
          {offline && ' · Ngoại tuyến'}
        </span>
      </button>
      {menuOpen && (
        <div className="menu" role="menu">
          <div className="menu-name" role="presentation">
            {name}
          </div>
          <button type="button" role="menuitem" className="menu-item" autoFocus onClick={signOut}>
            Đăng xuất
          </button>
          {!state.remembered && <p className="menu-note">Đóng ThingBlock là đăng xuất.</p>}
        </div>
      )}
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

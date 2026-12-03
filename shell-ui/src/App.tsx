import { useEffect, useState } from 'react';

import { AccountTile, SessionStrip } from './account/AccountTile';
import { AuthDialog } from './account/AuthDialog';
import { useEditorOpen, useIdentity } from './account/useIdentity';
import { openEditor } from './host';

interface Tile {
  id: string;
  label: string;
  /** Tiles without an action are shown disabled with "Sắp có". */
  action?: 'editor';
}

const TILES: Tile[] = [
  { id: 'free', label: 'Lập trình tự do', action: 'editor' },
  { id: 'robot', label: 'Nạp robot thật', action: 'editor' },
  { id: 'learn', label: 'Học từ đầu' },
  { id: 'fanroc', label: 'Luyện thi FanRoc' },
];

export function App() {
  const [error, setError] = useState<string | null>(null);
  const identity = useIdentity();
  const editorOpen = useEditorOpen();
  const [dialog, setDialog] = useState(false);
  const [stripDismissed, setStripDismissed] = useState(false);
  const [signedOut, setSignedOut] = useState(false);
  // Kept in memory only, and only for a person who ticked "Ghi nhớ tôi": the box is filled in again
  // if their session runs out. A shared computer starts empty.
  const [rememberedLogin, setRememberedLogin] = useState('');

  useEffect(() => {
    if (identity.state === 'expired') setStripDismissed(false);
    if (identity.state === 'signed_in') setDialog(false);
  }, [identity.state]);

  useEffect(() => {
    if (!signedOut) return;
    const id = setTimeout(() => setSignedOut(false), 4000);
    return () => clearTimeout(id);
  }, [signedOut]);

  const open = async () => {
    setError(null);
    try {
      await openEditor();
    } catch {
      setError('Không mở được cửa sổ lập trình. Hãy thử lại.');
    }
  };

  const showStrip = identity.state === 'expired' && !stripDismissed;

  // While the sign-in box is open the rest of the screen is out of reach, for the keyboard and for
  // screen readers alike.
  const background = dialog ? { 'aria-hidden': true, inert: '' } : {};

  return (
    <div className="home">
      <div className="home-body" {...background}>
      <header className="home-bar">
        <h1 className="home-title">ThingBlock</h1>
        <AccountTile
          state={identity}
          editorOpen={editorOpen}
          onSignIn={() => setDialog(true)}
          onSignedOut={() => {
            setRememberedLogin('');
            setSignedOut(true);
          }}
        />
      </header>
      {showStrip && (
        <SessionStrip
          state={identity}
          onSignIn={() => setDialog(true)}
          onDismiss={() => setStripDismissed(true)}
        />
      )}
      {signedOut && (
        <p className="toast" role="status">
          Đã đăng xuất.
        </p>
      )}
      <main className="home-main">
        {error && (
          <p className="home-error" role="alert">
            {error}
          </p>
        )}
        <ul className="tiles">
          {TILES.map((tile) => (
            <li key={tile.id}>
              <button
                type="button"
                className="tile"
                disabled={!tile.action}
                onClick={tile.action ? open : undefined}
              >
                <span className="tile-label">{tile.label}</span>
                {!tile.action && <span className="tile-soon">Sắp có</span>}
              </button>
            </li>
          ))}
        </ul>
      </main>
      </div>
      {dialog && (
        <AuthDialog
          initialLogin={rememberedLogin}
          onClose={() => setDialog(false)}
          onSignedIn={(login, remembered) => {
            setRememberedLogin(remembered ? login : '');
            setDialog(false);
          }}
        />
      )}
    </div>
  );
}

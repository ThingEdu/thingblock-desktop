import { useState } from 'react';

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

  const open = async () => {
    setError(null);
    try {
      await openEditor();
    } catch {
      setError('Không mở được cửa sổ lập trình. Hãy thử lại.');
    }
  };

  return (
    <div className="home">
      <header className="home-bar">
        <h1 className="home-title">ThingBlock</h1>
        <div className="account" aria-label="Tài khoản">
          <span className="account-name">Khách</span>
        </div>
      </header>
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
  );
}

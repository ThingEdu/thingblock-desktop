import { useEffect, useRef, type ReactNode } from 'react';

import logo from './assets/thingedu-logo.png';
import { BackButton } from './button';
import { Icon, type IconName } from './icons';
import { usePress, type Press } from './usePress';

export function Logo() {
  return <img className="te-logo" src={logo} alt="ThingEdu" />;
}

/** The top of the home screen: logo left, one thing right, the network pill in the middle. */
export function TopBar({ right, center }: { right?: ReactNode; center?: ReactNode }) {
  return (
    <header className="te-top">
      <Logo />
      {right}
      {center && <div className="te-top-center">{center}</div>}
    </header>
  );
}

/** The top of a sub-screen: `‹`, the title, what belongs on the right. */
export function NavBar({
  backLabel,
  onBack,
  title,
  children,
}: {
  backLabel: string;
  onBack: () => void;
  title?: string;
  children?: ReactNode;
}) {
  return (
    <header className="te-nav">
      <BackButton label={backLabel} onPress={onBack} />
      {title && <h1>{title}</h1>}
      {children}
    </header>
  );
}

/** Esc = `‹`. An open dialog or menu takes Esc first. */
export function useEscape(onEscape: (() => void) | null) {
  const handler = useRef(onEscape);
  handler.current = onEscape;
  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if (e.key === 'Escape' && !e.defaultPrevented && !e.isComposing) handler.current?.();
    };
    window.addEventListener('keydown', onKey);
    return () => window.removeEventListener('keydown', onKey);
  }, []);
}

/** The home screen: tiles on the left (or in the middle when signed in), the sign-in card right. */
export function HomeLayout({ signedIn, tiles, aside }: { signedIn: boolean; tiles: ReactNode; aside?: ReactNode }) {
  return (
    <main className={`te-home${signedIn ? ' te-home-signed' : ''}`}>
      <div className="te-tiles">{tiles}</div>
      {aside}
    </main>
  );
}

export interface TileProps {
  icon: IconName;
  name: string;
  onPress: Press;
  /** The whole row of the grid. */
  wide?: boolean;
  disabled?: boolean;
  /** Set it for a tile that needs a sign-in: a lock takes the arrow's place. */
  lockedLabel?: string;
  /** Opens in the browser: a diagonal arrow. */
  external?: boolean;
}

export function Tile({ icon, name, onPress, wide, disabled, lockedLabel, external }: TileProps) {
  const { pending, press } = usePress(onPress);
  return (
    <button type="button" className={`te-tile${wide ? ' te-tile-wide' : ''}`} disabled={disabled || pending} onClick={press}>
      <span className="te-tile-icon">
        <Icon name={icon} size={36} stroke={1.5} />
      </span>
      <span className="te-tile-name">{name}</span>
      {lockedLabel ? (
        <span className="te-go te-go-locked" role="img" aria-label={lockedLabel}>
          <Icon name="lock" size={20} stroke={2} />
        </span>
      ) : (
        <span className="te-go" aria-hidden="true">
          <Icon name={external ? 'ext' : 'arrow'} size={20} stroke={2} />
        </span>
      )}
    </button>
  );
}

/** The 372 wide card of the sign-in, forgotten password and new password. */
export function SignInCard({
  title,
  backLabel,
  onBack,
  email,
  children,
}: {
  title?: string;
  backLabel?: string;
  onBack?: () => void;
  /** Shown under the title, e.g. where the code was sent. */
  email?: string;
  children: ReactNode;
}) {
  return (
    <section className="te-card te-signin" aria-label={title}>
      {onBack && backLabel && (
        <div className="te-card-head">
          <BackButton label={backLabel} onPress={onBack} />
          {title && <h2>{title}</h2>}
        </div>
      )}
      {email && <p className="te-signin-email">{email}</p>}
      {children}
    </section>
  );
}

/** Under a `NavBar`; it alone scrolls. */
export function ScreenBody({ busy, children }: { busy?: boolean; children: ReactNode }) {
  return (
    <div className="te-body" aria-busy={busy || undefined}>
      {children}
    </div>
  );
}

/** Two columns of room cards. */
export function Columns({ children }: { children: ReactNode }) {
  return <div className="te-cols">{children}</div>;
}

/** The single column of the account screen, 520 at most. */
export function AccountColumn({ children }: { children: ReactNode }) {
  return <div className="te-account">{children}</div>;
}

export function Profile({ avatar, name, email }: { avatar: ReactNode; name: string; email?: string }) {
  return (
    <div className="te-profile">
      {avatar}
      <h1>{name}</h1>
      {email && <p>{email}</p>}
    </div>
  );
}

import { useEffect, useRef, useState, type ReactNode } from 'react';

import mark from './assets/thingedu-mark.png';
import { BackButton } from './button';
import { Avatar } from './controls';
import { Icon, type IconName } from './icons';
import { usePress, type Press } from './usePress';

/** The mark and the name. `sub` is the small line of the sidebar. */
export function Brand({ sub }: { sub?: string }) {
  return (
    <div className="te-brand">
      <span className="te-mark">
        <img src={mark} alt="" />
      </span>
      <span className="te-brand-name">
        <b>ThingEdu</b>
        {sub && <small>{sub}</small>}
      </span>
    </div>
  );
}

/** Signed out: the brand-coloured half that only introduces, and the white half that signs in. */
export function Split({ hero, tools, children }: { hero: ReactNode; tools?: ReactNode; children: ReactNode }) {
  return (
    <main className="te-split">
      <section className="te-hero">{hero}</section>
      <div className="te-pane">
        <div className="te-pane-tools">{tools}</div>
        <div className="te-pane-body">{children}</div>
      </div>
    </main>
  );
}

/** Signed in: the sidebar, then the top bar over the screen. */
export function Frame({ sidebar, topbar, children }: { sidebar: ReactNode; topbar: ReactNode; children: ReactNode }) {
  return (
    <div className="te-frame">
      {sidebar}
      <div className="te-main">
        {topbar}
        <main className="te-screen">{children}</main>
      </div>
    </div>
  );
}

export function Sidebar({ children }: { children: ReactNode }) {
  return <aside className="te-sidebar">{children}</aside>;
}

/** Who is signed in; it opens the account screen. */
export function AccountCard({
  name,
  detail,
  label,
  onPress,
}: {
  name: string;
  detail: string;
  /** Read by screen readers. */
  label: string;
  onPress: () => void;
}) {
  return (
    <button type="button" className="te-account-card" aria-label={label} title={name} onClick={onPress}>
      <Avatar name={name} />
      <span className="te-account-text">
        <b>{name}</b>
        <small>{detail}</small>
      </span>
      <span className="te-account-gear">
        <Icon name="gear" size={18} />
      </span>
    </button>
  );
}

export function NavGroup({ title, children }: { title?: string; children: ReactNode }) {
  return (
    <nav className="te-nav-group" aria-label={title}>
      {title && <h2 aria-hidden="true">{title}</h2>}
      {children}
    </nav>
  );
}

export function NavItem({
  icon,
  current,
  external,
  disabled,
  sub,
  onPress,
  children,
}: {
  /** Belongs to the entry above it. */
  sub?: boolean;
  icon: IconName;
  current?: boolean;
  /** Opens in the browser. */
  external?: boolean;
  disabled?: boolean;
  onPress: Press;
  children: ReactNode;
}) {
  const { pending, press } = usePress(onPress);
  return (
    <button
      type="button"
      className={sub ? 'te-navitem te-navitem-sub' : 'te-navitem'}
      aria-current={current ? 'page' : undefined}
      disabled={disabled || pending}
      onClick={press}
    >
      <Icon name={icon} size={20} />
      <span>{children}</span>
      {external && (
        <span className="te-navitem-ext">
          <Icon name="ext" size={14} />
        </span>
      )}
    </button>
  );
}

/** The open location, above the devices entry. It only names it: there is nothing to choose yet. */
export function LocationButton({ label, name }: { label: string; name: string }) {
  return (
    <button type="button" className="te-location" aria-label={`${label}: ${name}`} title={name} disabled>
      <Icon name="hub" size={18} />
      <span>{name}</span>
    </button>
  );
}

/** Now, read again every second so the minute turns on time. */
function useNow(): Date {
  const [now, setNow] = useState(() => new Date());
  useEffect(() => {
    // The same minute gives the same object back, so nothing is drawn again for it.
    const id = setInterval(
      () => setNow((old) => (Math.floor(Date.now() / 60000) === Math.floor(old.getTime() / 60000) ? old : new Date())),
      1000,
    );
    return () => clearInterval(id);
  }, []);
  return now;
}

/** The clock of the computer, the day and the date in the app's language; `right` ends the bar. */
export function ClockBar({ locale, right }: { locale: string; right?: ReactNode }) {
  const now = useNow();
  const time = new Intl.DateTimeFormat(locale, { hour: '2-digit', minute: '2-digit', hourCycle: 'h23' }).format(now);
  const day = new Intl.DateTimeFormat(locale, { weekday: 'long' }).format(now);
  const date = new Intl.DateTimeFormat(locale, { day: '2-digit', month: '2-digit', year: 'numeric' }).format(now);
  return (
    <header className="te-topbar">
      <span className="te-clock-icon">
        <Icon name="clock" size={19} />
      </span>
      <span className="te-time">{time}</span>
      <span className="te-rule" />
      <span className="te-date">
        {day}
        <small>{date}</small>
      </span>
      <span className="te-grow" />
      {right}
    </header>
  );
}

/** A product: its picture, name and one line. Without `onPress` it only introduces and nothing is pressed. */
export function ProductCard({
  art,
  tone,
  name,
  line,
  external,
  disabled,
  onPress,
}: {
  art: string;
  tone: 'blue' | 'orange' | 'teal';
  name: string;
  line: string;
  external?: boolean;
  disabled?: boolean;
  onPress?: Press;
}) {
  const { pending, press } = usePress(onPress);
  const inner = (
    <>
      <span className={`te-product-art te-product-art-${tone}`}>
        <img src={art} alt="" />
      </span>
      <span className="te-product-text">
        <span className="te-product-name">
          <b>{name}</b>
          {onPress && (
            <span className="te-product-go">
              <Icon name={external ? 'ext' : 'arrow'} size={17} />
            </span>
          )}
        </span>
        <span className="te-product-line">{line}</span>
      </span>
    </>
  );
  return onPress ? (
    <button type="button" className="te-product" disabled={disabled || pending} onClick={press}>
      {inner}
    </button>
  ) : (
    <div className="te-product te-product-intro">{inner}</div>
  );
}

export function Products({ children }: { children: ReactNode }) {
  return <div className="te-products">{children}</div>;
}

/** The devices, apart from the products and drawn as a strip. Without `onPress` it only introduces. */
export function DeviceBand({
  title,
  line,
  disabled,
  onPress,
}: {
  title: string;
  line?: string;
  disabled?: boolean;
  onPress?: Press;
}) {
  const { pending, press } = usePress(onPress);
  const inner = (
    <>
      <span className="te-band-icon">
        <Icon name="devices" size={22} />
      </span>
      <span className="te-band-text">
        <b>{title}</b>
        {line && <small>{line}</small>}
      </span>
      {onPress && (
        <span className="te-band-go">
          <Icon name="arrow" size={17} />
        </span>
      )}
    </>
  );
  return onPress ? (
    <button type="button" className="te-band" disabled={disabled || pending} onClick={press}>
      {inner}
    </button>
  ) : (
    <div className="te-band te-band-intro">{inner}</div>
  );
}

/** The top of a sub-screen: the back arrow, the title, what belongs on the right. */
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

/** Esc = back. An open dialog or menu takes Esc first. */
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

/** The column of the sign-in, forgotten password and new password. */
export function SignInCard({
  title,
  backLabel,
  onBack,
  sub,
  children,
}: {
  title?: string;
  backLabel?: string;
  onBack?: () => void;
  /** Under the title, e.g. where the code was sent. */
  sub?: string;
  children: ReactNode;
}) {
  return (
    <section className="te-signin" aria-label={title}>
      {onBack && backLabel && (
        <button type="button" className="te-link te-signin-back" onClick={onBack}>
          <Icon name="back" size={16} />
          {backLabel}
        </button>
      )}
      {title && <h1>{title}</h1>}
      {sub && <p className="te-signin-sub">{sub}</p>}
      {children}
    </section>
  );
}

/** Under a `NavBar` or alone; it scrolls when the screen is long. */
export function ScreenBody({ busy, children }: { busy?: boolean; children: ReactNode }) {
  return (
    <div className="te-body" aria-busy={busy || undefined}>
      {children}
    </div>
  );
}

/** Two columns of group cards. */
export function Columns({ children }: { children: ReactNode }) {
  return <div className="te-cols">{children}</div>;
}

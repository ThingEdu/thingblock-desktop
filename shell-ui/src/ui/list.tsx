import { type ReactNode } from 'react';

import { Icon, type IconName } from './icons';
import { usePress, type Press } from './usePress';

export function Card({ className = '', children }: { className?: string; children: ReactNode }) {
  return <div className={`te-card ${className}`.trim()}>{children}</div>;
}

export function SectionHeader({ children }: { children: ReactNode }) {
  return <h2 className="te-section">{children}</h2>;
}

/** A card of rows. */
export function ListCard({ children }: { children: ReactNode }) {
  return <Card className="te-list">{children}</Card>;
}

export function StatusDot({ tone, children }: { tone: 'ok' | 'off' | 'bad'; children: ReactNode }) {
  return (
    <>
      <i className={`te-dot te-dot-${tone}`} aria-hidden="true" />
      {children}
    </>
  );
}

export interface RowProps {
  title: ReactNode;
  icon?: IconName;
  /** Under the title, e.g. a `StatusDot`. */
  subtitle?: ReactNode;
  /** The one thing on the right: a value, a control, a mark. Not a control when `onPress` is set. */
  trailing?: ReactNode;
  /** With it the row is a button; without it nothing on the row can be pressed. */
  onPress?: Press;
}

export function Row({ title, icon, subtitle, trailing, onPress }: RowProps) {
  const { pending, press } = usePress(onPress);
  const className = `te-row${icon ? '' : ' te-row-plain'}`;
  const inner = (
    <>
      {icon && (
        <span className="te-row-icon">
          <Icon name={icon} size={22} />
        </span>
      )}
      <span className="te-row-text">
        {title}
        {subtitle && <small>{subtitle}</small>}
      </span>
      {trailing && <span className="te-row-trailing">{trailing}</span>}
    </>
  );
  return onPress ? (
    <button type="button" className={className} disabled={pending} onClick={press}>
      {inner}
    </button>
  ) : (
    <div className={className}>{inner}</div>
  );
}

export type Tone = 'blue' | 'teal' | 'orange' | 'purple' | 'gray';

/** The tinted square an icon sits in. */
export function IconBox({ icon, tone = 'blue' }: { icon: IconName; tone?: Tone }) {
  return (
    <span className={`te-iconbox te-iconbox-${tone}`}>
      <Icon name={icon} size={22} />
    </span>
  );
}

/** One card of the account screen; with `onPress` the whole card is a button. */
export function SettingCard({
  lead,
  title,
  detail,
  trailing,
  onPress,
}: {
  lead: ReactNode;
  title: ReactNode;
  detail?: ReactNode;
  trailing?: ReactNode;
  onPress?: Press;
}) {
  const { pending, press } = usePress(onPress);
  const inner = (
    <>
      {lead}
      <span className="te-setting-text">
        <b>{title}</b>
        {detail && <small>{detail}</small>}
      </span>
      {trailing && <span className="te-setting-trailing">{trailing}</span>}
    </>
  );
  return onPress ? (
    <button type="button" className="te-card te-setting" disabled={pending} onClick={press}>
      {inner}
    </button>
  ) : (
    <div className="te-card te-setting">{inner}</div>
  );
}

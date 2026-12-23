import { type ReactNode } from 'react';

import { Button } from './button';
import { Icon, type IconName } from './icons';
import { Card } from './list';
import { type Press } from './usePress';

/** Nothing to show, or it could not be loaded: one icon, one line, at most one button. */
export function EmptyState({
  icon,
  title,
  hint,
  error,
  actionLabel,
  onAction,
}: {
  icon: IconName;
  title: string;
  hint?: string;
  error?: boolean;
  actionLabel?: string;
  onAction?: Press;
}) {
  return (
    <div className={`te-empty${error ? ' te-empty-error' : ''}`}>
      <span className="te-empty-icon">
        <Icon name={icon} size={56} stroke={1.2} />
      </span>
      <h2 role={error ? 'alert' : undefined}>{title}</h2>
      {hint && <p>{hint}</p>}
      {actionLabel && onAction && <Button onPress={onAction}>{actionLabel}</Button>}
    </div>
  );
}

export function Skeleton({ width, height, radius }: { width: number | string; height: number; radius?: number }) {
  return <span className="te-skeleton" aria-hidden="true" style={{ width, height, borderRadius: radius }} />;
}

/** A room's placeholder: its name, then rows shaped like `Row`; `widths` are title widths in percent. */
export function SkeletonList({ widths }: { widths: readonly number[] }) {
  return (
    <div>
      <div className="te-section te-skeleton-section">
        <Skeleton width={90} height={12} />
      </div>
      <Card className="te-list">
        {widths.map((width, i) => (
          <div key={i} className="te-row">
            <Skeleton width={26} height={26} radius={8} />
            <span className="te-row-text te-skeleton-text">
              <Skeleton width={`${width}%`} height={15} />
              <Skeleton width="22%" height={11} />
            </span>
          </div>
        ))}
      </Card>
    </div>
  );
}

/** The dark "Chưa có mạng" pill; put it in `TopBar`'s `center`. */
export function NetworkBanner({ children }: { children: ReactNode }) {
  return (
    <p className="te-banner" role="status">
      <Icon name="wifioff" size={20} stroke={2} />
      {children}
    </p>
  );
}

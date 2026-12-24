import { createContext, forwardRef, useContext, type ButtonHTMLAttributes, type ReactNode } from 'react';

import { Icon, type IconName } from './icons';
import { usePress, type Press } from './usePress';

/** True while the surrounding `Form` is sending: its submit button is then really disabled. */
export const FormPending = createContext(false);

type Native = Omit<ButtonHTMLAttributes<HTMLButtonElement>, 'onClick'>;

interface PressableProps extends Native {
  /** Return the promise of the work to have the button locked until it settles. */
  onPress?: Press;
}

const Pressable = forwardRef<HTMLButtonElement, PressableProps>(function Pressable(
  { onPress, disabled, type = 'button', ...rest },
  ref,
) {
  const { pending, press } = usePress(onPress);
  const sending = useContext(FormPending) && type === 'submit';
  return (
    <button
      {...rest}
      ref={ref}
      type={type}
      disabled={disabled || pending || sending}
      aria-busy={pending || sending || undefined}
      onClick={press}
    />
  );
});

type ButtonProps = PressableProps & {
  variant?: 'primary' | 'secondary';
  /** The arrow after the label of a step that goes on. */
  arrow?: boolean;
};

/** The pill; at most one primary per screen. `secondary` is the grey one. */
export const Button = forwardRef<HTMLButtonElement, ButtonProps>(function Button(
  { variant = 'primary', arrow, className = '', children, ...rest },
  ref,
) {
  return (
    <Pressable {...rest} ref={ref} className={`te-btn te-btn-${variant} ${className}`.trim()}>
      {children}
      {arrow && <Icon name="arrow" size={16} />}
    </Pressable>
  );
});

/** A blue text button; `external` adds the mark of things that open in the browser. */
export function LinkButton({
  external,
  children,
  className = '',
  ...rest
}: PressableProps & { external?: boolean }) {
  return (
    <Pressable {...rest} className={`te-link ${className}`.trim()}>
      {children}
      {external && <Icon name="ext" size={14} />}
    </Pressable>
  );
}

interface IconButtonProps extends PressableProps {
  /** Read by screen readers and shown on hover. */
  label: string;
  icon: IconName;
  iconSize?: number;
  tone?: 'primary' | 'ink';
  children?: ReactNode;
}

/** A round 40 button with only an icon. */
export function IconButton({ label, icon, iconSize = 22, tone = 'primary', ...rest }: IconButtonProps) {
  return (
    <Pressable {...rest} className={`te-icon-btn te-icon-btn-${tone}`} aria-label={label} title={label}>
      <Icon name={icon} size={iconSize} />
    </Pressable>
  );
}

/** The back arrow of a sub-screen. */
export function BackButton({ label, ...rest }: Omit<PressableProps, 'children'> & { label: string }) {
  return <IconButton {...rest} label={label} icon="back" />;
}

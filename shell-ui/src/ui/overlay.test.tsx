import { act, fireEvent, render, screen } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import { StrictMode, useState } from 'react';
import { describe, expect, it, vi } from 'vitest';

import { TextField } from './fields';
import { Dialog, TOAST_MS, useToast } from './overlay';

function Page({ onLogout, onClosed }: { onLogout: () => void | Promise<void>; onClosed?: () => void }) {
  const [open, setOpen] = useState(false);
  return (
    <>
      <button onClick={() => setOpen(true)}>Đăng xuất</button>
      <Dialog
        open={open}
        title="Đăng xuất?"
        onClose={() => setOpen(false)}
        onClosed={onClosed}
        actions={[
          { label: 'Huỷ', onPress: () => setOpen(false) },
          { label: 'Đồng ý', onPress: onLogout },
        ]}
      />
    </>
  );
}

const trigger = () => screen.getByText('Đăng xuất', { selector: 'button' });
const pageRoot = () => trigger().closest('body > div')!;

describe('dialog', () => {
  it('starts on the first button, traps Tab and makes the page behind inert', async () => {
    render(<Page onLogout={() => undefined} />);
    await userEvent.click(trigger());
    expect(screen.getByRole('button', { name: 'Huỷ' })).toHaveFocus();
    expect(pageRoot()).toHaveAttribute('inert');
    await userEvent.tab();
    await userEvent.tab();
    expect(screen.getByRole('button', { name: 'Huỷ' })).toHaveFocus();
    await userEvent.tab({ shift: true });
    expect(screen.getByRole('button', { name: 'Đồng ý' })).toHaveFocus();
  });

  it('Esc closes, gives focus back and reports closed once', async () => {
    const closed = vi.fn(() => expect(pageRoot()).not.toHaveAttribute('inert'));
    render(<Page onLogout={() => undefined} onClosed={closed} />);
    expect(closed).not.toHaveBeenCalled();
    await userEvent.click(trigger());
    await userEvent.keyboard('{Escape}');
    expect(screen.queryByRole('alertdialog')).toBeNull();
    expect(trigger()).toHaveFocus();
    expect(closed).toHaveBeenCalledTimes(1);
  });

  it('a click on the background closes; one that started in the box does not', async () => {
    render(<Page onLogout={() => undefined} />);
    await userEvent.click(trigger());
    const scrim = () => document.querySelector('.te-overlay')!;
    fireEvent.mouseDown(screen.getByRole('alertdialog'));
    fireEvent.click(scrim());
    expect(screen.getByRole('alertdialog')).toBeInTheDocument();
    await userEvent.click(scrim());
    expect(screen.queryByRole('alertdialog')).toBeNull();
  });

  it('runs an action once and locks everything while it runs', async () => {
    const logout = vi.fn(() => new Promise<void>(() => undefined));
    render(<Page onLogout={logout} />);
    await userEvent.click(trigger());
    await userEvent.dblClick(screen.getByRole('button', { name: 'Đồng ý' }));
    await userEvent.keyboard('{Escape}');
    await userEvent.click(document.querySelector('.te-overlay')!);
    expect(logout).toHaveBeenCalledTimes(1);
    expect(screen.getByRole('button', { name: 'Huỷ' })).toBeDisabled();
    expect(screen.getByRole('alertdialog')).toBeInTheDocument();
  });

  it('puts the cursor in its field (also under StrictMode) and stacks three choices', () => {
    render(
      <StrictMode>
        <Dialog
          title="Lưu thay đổi?"
          onClose={() => undefined}
          actions={[
            { label: 'Lưu', onPress: () => undefined },
            { label: 'Không lưu', onPress: () => undefined, tone: 'bad' },
            { label: 'Huỷ', onPress: () => undefined },
          ]}
        >
          <TextField label="Mật khẩu" value="" onChange={() => undefined} />
        </Dialog>
      </StrictMode>,
    );
    expect(screen.getByLabelText('Mật khẩu')).toHaveFocus();
    expect(document.querySelector('.te-dialog-actions')).toHaveClass('te-dialog-stacked');
    expect(screen.getByRole('button', { name: 'Không lưu' })).toHaveClass('te-bad');
  });
});

describe('toast', () => {
  it('goes away after 2.6 seconds; showing it again restarts the time', () => {
    vi.useFakeTimers();
    let show!: (text: string) => void;
    function Host() {
      const { toast, showToast } = useToast();
      show = showToast;
      return <>{toast}</>;
    }
    render(<Host />);
    expect(screen.getByRole('status')).toBeEmptyDOMElement();
    act(() => show('Đã gửi lại mã.'));
    act(() => void vi.advanceTimersByTime(2000));
    act(() => show('Đã gửi lại mã.'));
    act(() => void vi.advanceTimersByTime(TOAST_MS - 1));
    expect(screen.getByRole('status')).toHaveTextContent('Đã gửi lại mã.');
    act(() => void vi.advanceTimersByTime(1));
    expect(screen.getByRole('status')).toBeEmptyDOMElement();
  });
});

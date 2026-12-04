import { act, render, screen, waitFor } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import { describe, expect, it, vi } from 'vitest';

import { App } from '../App';
import { called, emit, handlers } from '../test/tauriMock';

async function openLogin() {
  const user = userEvent.setup(vi.isFakeTimers() ? { advanceTimers: vi.advanceTimersByTime.bind(vi) } : {});
  render(<App />);
  await user.click(screen.getByRole('button', { name: 'Đăng nhập' }));
  return user;
}

const fill = async (user: ReturnType<typeof userEvent.setup>, login: string, password = 'mat-khau') => {
  await user.type(screen.getByLabelText('Email hoặc tên đăng nhập'), login);
  await user.type(screen.getByLabelText('Mật khẩu'), password);
};

describe('B1 sign-in', () => {
  it('has one box for everyone, remember off by default, and the three small links', async () => {
    await openLogin();
    const dialog = screen.getByRole('dialog', { name: 'Đăng nhập' });
    expect(dialog).toHaveAttribute('aria-modal', 'true');
    expect(screen.getByLabelText('Email hoặc tên đăng nhập')).toHaveFocus();
    expect(screen.getByText('Học sinh gõ mã của em, ví dụ tb100001.')).toBeInTheDocument();
    expect(screen.getByLabelText('Ghi nhớ tôi trên máy này')).not.toBeChecked();
    expect(screen.getByText('Chỉ bật trên máy của riêng bạn.')).toBeInTheDocument();
    expect(screen.getByRole('button', { name: 'Quên mật khẩu?' })).toBeInTheDocument();
    expect(screen.getByRole('button', { name: /Tạo tài khoản/ })).toHaveTextContent('mở trình duyệt');
    expect(screen.getByRole('button', { name: 'Vào lớp bằng mã lớp' })).toBeInTheDocument();
    expect(screen.queryByRole('tab')).toBeNull();
  });

  it('sends what was typed, with remember as chosen, and clears the password at once', async () => {
    let release: (value: unknown) => void = () => undefined;
    handlers.set('identity_login', () => new Promise((resolve) => (release = resolve)));
    const user = await openLogin();
    await fill(user, 'co.lan@example.com', 'bi-mat-1');
    await user.click(screen.getByLabelText('Ghi nhớ tôi trên máy này'));
    await user.click(screen.getByRole('button', { name: 'Đăng nhập' }));

    expect(called('identity_login')[0].args).toEqual({
      login: 'co.lan@example.com',
      password: 'bi-mat-1',
      remember: true,
    });
    expect(screen.getByRole('button', { name: 'Đang đăng nhập…' })).toBeDisabled();
    expect(screen.getByLabelText('Mật khẩu')).toHaveValue('');
    await act(async () => release({ next: 'signed_in' }));
  });

  it('says which box is empty instead of doing nothing, and sends nothing', async () => {
    const user = await openLogin();
    await user.click(screen.getByRole('button', { name: 'Đăng nhập' }));
    expect(screen.getByText('Nhập email hoặc tên đăng nhập.')).toBeInTheDocument();
    expect(screen.getByLabelText('Email hoặc tên đăng nhập')).toHaveFocus();

    await user.type(screen.getByLabelText('Email hoặc tên đăng nhập'), 'tb100001');
    await user.click(screen.getByRole('button', { name: 'Đăng nhập' }));
    expect(screen.getByText('Nhập mật khẩu.')).toBeInTheDocument();
    expect(screen.getByLabelText('Mật khẩu')).toHaveFocus();
    expect(called('identity_login')).toHaveLength(0);

    await user.type(screen.getByLabelText('Mật khẩu'), 'x');
    expect(screen.queryByText('Nhập mật khẩu.')).toBeNull();
  });

  it('closes the dialog when signed in', async () => {
    handlers.set('identity_login', () => ({ next: 'signed_in' }));
    const user = await openLogin();
    await fill(user, 'tb100001');
    await user.click(screen.getByRole('button', { name: 'Đăng nhập' }));
    await waitFor(() => expect(screen.queryByRole('dialog')).toBeNull());
  });

  it('shows the student hint only for text without an @', async () => {
    const user = await openLogin();
    expect(screen.queryByText('Em quên mật khẩu? Nhờ mentor đặt lại cho em.')).toBeNull();
    await user.type(screen.getByLabelText('Email hoặc tên đăng nhập'), 'tb100001');
    expect(screen.getByText('Em quên mật khẩu? Nhờ mentor đặt lại cho em.')).toBeInTheDocument();
  });

  it.each([
    ['invalid_credentials', 'co.lan@example.com', 'Email hoặc mật khẩu chưa đúng.'],
    ['invalid_credentials', 'tb100001', 'Tên đăng nhập hoặc mật khẩu chưa đúng.'],
    ['locked', 'co.lan@example.com', 'Đăng nhập bị tạm khoá vì nhập sai nhiều lần. Thử lại sau 15 phút.'],
    ['locked', 'tb100001', 'Đăng nhập bị tạm khoá vì nhập sai nhiều lần. Thử lại sau 15 phút, hoặc nhờ mentor mở khoá.'],
    ['account_disabled', 'co.lan@example.com', 'Tài khoản này đang bị khoá. Liên hệ email hỗ trợ ThingEdu hoặc quản trị trung tâm của bạn.'],
    ['account_support', 'co.lan@example.com', 'Tài khoản này cần được hỗ trợ trước khi dùng. Liên hệ email hỗ trợ ThingEdu hoặc quản trị trung tâm của bạn.'],
    ['offline', 'co.lan@example.com', 'Chưa có mạng. ThingBlock vẫn dùng được; đăng nhập khi có mạng.'],
    ['busy', 'co.lan@example.com', 'Máy chủ tài khoản đang bận. Thử lại sau ít phút. ThingBlock vẫn dùng được.'],
    ['not_configured', 'co.lan@example.com', 'Chưa kết nối được máy chủ tài khoản. ThingBlock vẫn dùng được như khách.'],
    ['timeout', 'co.lan@example.com', 'Chưa kết nối được máy chủ tài khoản. ThingBlock vẫn dùng được.'],
  ])('%s for %s says: %s', async (code, login, text) => {
    handlers.set('identity_login', () => {
      throw { code, retryAfterSec: 900 };
    });
    const user = await openLogin();
    await fill(user, login);
    await user.click(screen.getByRole('button', { name: 'Đăng nhập' }));
    expect(await screen.findByRole('alert')).toHaveTextContent(text);
    // What was typed is kept, apart from the password.
    expect(screen.getByLabelText('Email hoặc tên đăng nhập')).toHaveValue(login);
    expect(screen.getByRole('dialog')).toBeInTheDocument();
  });

  it('offers "Quên mật khẩu?" next to a wrong-email error', async () => {
    handlers.set('identity_login', () => {
      throw { code: 'invalid_credentials' };
    });
    const user = await openLogin();
    await fill(user, 'co.lan@example.com');
    await user.click(screen.getByRole('button', { name: 'Đăng nhập' }));
    await screen.findByRole('alert');
    expect(screen.getAllByRole('button', { name: 'Quên mật khẩu?' })).toHaveLength(2);
  });

  it('offers Huỷ after five seconds and drops the answer when pressed', async () => {
    vi.useFakeTimers({ shouldAdvanceTime: true });
    handlers.set('identity_login', () => new Promise(() => undefined));
    const user = await openLogin();
    await fill(user, 'co.lan@example.com');
    await user.click(screen.getByRole('button', { name: 'Đăng nhập' }));
    expect(screen.queryByRole('button', { name: 'Huỷ' })).toBeNull();
    await act(async () => {
      await vi.advanceTimersByTimeAsync(5100);
    });
    await user.click(await screen.findByRole('button', { name: 'Huỷ' }));
    expect(called('identity_cancel')).toHaveLength(1);
    expect(screen.getByRole('button', { name: 'Đăng nhập' })).toBeEnabled();
  });

  it('goes to the code screen for an email that has not used its code', async () => {
    handlers.set('identity_login', () => ({ next: 'need_code', email: 'co.lan@example.com' }));
    const user = await openLogin();
    await fill(user, 'co.lan@example.com');
    await user.click(screen.getByRole('button', { name: 'Đăng nhập' }));
    expect(await screen.findByRole('dialog', { name: 'Nhập mã trong email' })).toBeInTheDocument();
  });

  it('goes to the new-password screen for a student with a temporary password', async () => {
    handlers.set('identity_login', () => ({ next: 'password_change', expiresAt: 1 }));
    const user = await openLogin();
    await fill(user, 'tb100001');
    await user.click(screen.getByRole('button', { name: 'Đăng nhập' }));
    expect(await screen.findByRole('dialog', { name: 'Đặt mật khẩu mới' })).toBeInTheDocument();
  });

  it('closes on Esc and stays a guest', async () => {
    const user = await openLogin();
    await user.keyboard('{Escape}');
    expect(screen.queryByRole('dialog')).toBeNull();
    expect(screen.getByText('Khách')).toBeInTheDocument();
  });

  it('keeps Tab inside the dialog', async () => {
    const user = await openLogin();
    const dialog = screen.getByRole('dialog');
    for (let i = 0; i < 20; i++) {
      await user.tab();
      expect(dialog.contains(document.activeElement)).toBe(true);
    }
    await user.tab({ shift: true });
    expect(dialog.contains(document.activeElement)).toBe(true);
  });

  it('works from the keyboard alone: Enter sends', async () => {
    handlers.set('identity_login', () => ({ next: 'signed_in' }));
    const user = await openLogin();
    await user.type(screen.getByLabelText('Email hoặc tên đăng nhập'), 'tb100001');
    await user.tab();
    await user.keyboard('mat-khau{Enter}');
    await waitFor(() => expect(called('identity_login')).toHaveLength(1));
  });

  it('shows and hides the password', async () => {
    const user = await openLogin();
    const box = screen.getByLabelText('Mật khẩu');
    expect(box).toHaveAttribute('type', 'password');
    await user.click(screen.getByRole('button', { name: 'Hiện' }));
    expect(box).toHaveAttribute('type', 'text');
    await user.click(screen.getByRole('button', { name: 'Ẩn' }));
    expect(box).toHaveAttribute('type', 'password');
  });

  it('opens the class-code page in the browser, or shows the address when it cannot', async () => {
    handlers.set('identity_open_web', () => ({ url: 'https://tn.example.com/join', opened: false }));
    const user = await openLogin();
    await user.click(screen.getByRole('button', { name: 'Vào lớp bằng mã lớp' }));
    expect(called('identity_open_web')[0].args).toEqual({ page: 'join' });
    expect(await screen.findByText('https://tn.example.com/join')).toBeInTheDocument();
    expect(screen.getByRole('button', { name: 'Sao chép' })).toBeInTheDocument();
  });

  it('closes by itself when the shell reports a sign-in', async () => {
    const user = await openLogin();
    expect(screen.getByRole('dialog')).toBeInTheDocument();
    await act(async () =>
      emit('identity://changed', { state: 'signed_in', displayName: 'Cô Lan', remembered: false }),
    );
    expect(screen.queryByRole('dialog')).toBeNull();
    expect(user).toBeDefined();
  });
});

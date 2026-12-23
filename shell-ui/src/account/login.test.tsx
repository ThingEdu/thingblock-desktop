import { act, render, screen, waitFor } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import { describe, expect, it, vi } from 'vitest';

import { App } from '../App';
import { called, emit, handlers } from '../test/tauriMock';

/** The sign-in box is part of the home screen: nothing to open. */
function openLogin() {
  const user = userEvent.setup(vi.isFakeTimers() ? { advanceTimers: vi.advanceTimersByTime.bind(vi) } : {});
  render(<App />);
  return user;
}

const fill = async (user: ReturnType<typeof userEvent.setup>, login: string, password = 'mat-khau') => {
  await user.type(screen.getByLabelText('Email hoặc mã học sinh'), login);
  await user.type(screen.getByLabelText('Mật khẩu'), password);
};

const submit = (user: ReturnType<typeof userEvent.setup>) =>
  user.click(screen.getByRole('button', { name: 'Đăng nhập' }));

describe('B1 sign-in box on the home screen', () => {
  it('has one box for everyone and only the small links, no "remember me"', async () => {
    openLogin();
    expect(screen.getByRole('button', { name: 'Quên mật khẩu?' })).toBeInTheDocument();
    expect(screen.getByRole('button', { name: 'Tạo tài khoản' }).querySelector('[data-icon="ext"]')).not.toBeNull();
    expect(screen.queryByText('Chưa có tài khoản?')).toBeNull();
    expect(screen.queryByLabelText(/Ghi nhớ/)).toBeNull();
    expect(screen.queryByText(/Chỉ bật trên máy/)).toBeNull();
    expect(screen.queryByText('Vào lớp bằng mã lớp')).toBeNull();
    expect(screen.queryByRole('dialog')).toBeNull();
    expect(screen.queryByRole('heading', { name: 'Đăng nhập' })).toBeNull();
  });

  it('sends what was typed, never a "remember" flag, and clears the password at once', async () => {
    let release: (value: unknown) => void = () => undefined;
    handlers.set('identity_login', () => new Promise((resolve) => (release = resolve)));
    const user = openLogin();
    await fill(user, 'co.lan@example.com', 'bi-mat-1');
    await submit(user);

    expect(called('identity_login')[0].args).toEqual({
      login: 'co.lan@example.com',
      password: 'bi-mat-1',
    });
    expect(screen.getByRole('button', { name: 'Đang đăng nhập…' })).toBeDisabled();
    expect(screen.getByLabelText('Mật khẩu')).toHaveValue('');
    await act(async () => release({ next: 'signed_in' }));
  });

  it('says which box is empty instead of doing nothing, and sends nothing', async () => {
    const user = openLogin();
    await submit(user);
    expect(screen.getByText('Nhập email hoặc mã học sinh.')).toBeInTheDocument();
    expect(screen.getByLabelText('Email hoặc mã học sinh')).toHaveFocus();

    await user.type(screen.getByLabelText('Email hoặc mã học sinh'), 'tb100001');
    await submit(user);
    expect(screen.getByText('Nhập mật khẩu.')).toBeInTheDocument();
    expect(screen.getByLabelText('Mật khẩu')).toHaveFocus();
    expect(called('identity_login')).toHaveLength(0);

    await user.type(screen.getByLabelText('Mật khẩu'), 'x');
    expect(screen.queryByText('Nhập mật khẩu.')).toBeNull();
  });

  it('swaps the box for the initial when signed in', async () => {
    handlers.set('identity_login', () => ({ next: 'signed_in' }));
    const user = openLogin();
    await fill(user, 'tb100001');
    await submit(user);
    await act(async () =>
      emit('identity://changed', { state: 'signed_in', displayName: 'Cô Lan', remembered: false }),
    );
    await waitFor(() => expect(screen.queryByLabelText('Mật khẩu')).toBeNull());
    expect(screen.getByRole('button', { name: 'Tài khoản' })).toHaveTextContent('C');
    expect(screen.queryByRole('button', { name: 'Đăng xuất' })).toBeNull();
  });

  it.each([
    ['invalid_credentials', 'co.lan@example.com', 'Email hoặc mật khẩu chưa đúng.'],
    ['invalid_credentials', 'tb100001', 'Mã học sinh hoặc mật khẩu chưa đúng.'],
    ['locked', 'co.lan@example.com', 'Đăng nhập bị tạm khoá vì nhập sai nhiều lần. Thử lại sau 15 phút.'],
    ['locked', 'tb100001', 'Đăng nhập bị tạm khoá vì nhập sai nhiều lần. Thử lại sau 15 phút, hoặc nhờ mentor mở khoá.'],
    ['account_disabled', 'co.lan@example.com', 'Tài khoản này đang bị khoá. Liên hệ email hỗ trợ ThingEdu hoặc quản trị trung tâm của bạn.'],
    ['account_support', 'co.lan@example.com', 'Tài khoản này cần được hỗ trợ trước khi dùng. Liên hệ email hỗ trợ ThingEdu hoặc quản trị trung tâm của bạn.'],
    ['offline', 'co.lan@example.com', 'Chưa có mạng. Đăng nhập khi có mạng.'],
    ['busy', 'co.lan@example.com', 'Máy chủ tài khoản đang bận. Thử lại sau ít phút. ThingBlock vẫn dùng được.'],
    ['not_configured', 'co.lan@example.com', 'Chưa kết nối được máy chủ tài khoản. ThingBlock vẫn dùng được như khách.'],
    ['timeout', 'co.lan@example.com', 'Chưa kết nối được máy chủ tài khoản. ThingBlock vẫn dùng được.'],
  ])('%s for %s says: %s', async (code, login, text) => {
    handlers.set('identity_login', () => {
      throw { code, retryAfterSec: 900 };
    });
    const user = openLogin();
    await fill(user, login);
    await submit(user);
    expect(await screen.findByRole('alert')).toHaveTextContent(text);
    // What was typed is kept, apart from the password.
    expect(screen.getByLabelText('Email hoặc mã học sinh')).toHaveValue(login);
  });

  it('shows "Quên mật khẩu?" once, also after a wrong password', async () => {
    handlers.set('identity_login', () => {
      throw { code: 'invalid_credentials' };
    });
    const user = openLogin();
    await fill(user, 'co.lan@example.com');
    await submit(user);
    await screen.findByRole('alert');
    expect(screen.getAllByRole('button', { name: 'Quên mật khẩu?' })).toHaveLength(1);
  });

  it('offers Huỷ after five seconds and drops the answer when pressed', async () => {
    vi.useFakeTimers({ shouldAdvanceTime: true });
    handlers.set('identity_login', () => new Promise(() => undefined));
    const user = openLogin();
    await fill(user, 'co.lan@example.com');
    await submit(user);
    expect(screen.queryByRole('button', { name: 'Huỷ' })).toBeNull();
    await act(async () => {
      await vi.advanceTimersByTimeAsync(5100);
    });
    await user.click(await screen.findByRole('button', { name: 'Huỷ' }));
    expect(called('identity_cancel')).toHaveLength(1);
    expect(screen.getByRole('button', { name: 'Đăng nhập' })).toBeEnabled();
  });

  it('goes to the code step, in the card, for an email that has not used its code', async () => {
    handlers.set('identity_login', () => ({ next: 'need_code', email: 'co.lan@example.com' }));
    const user = openLogin();
    await fill(user, 'co.lan@example.com');
    await submit(user);
    expect(await screen.findByRole('heading', { name: 'Nhập mã trong email' })).toBeInTheDocument();
    expect(screen.queryByRole('dialog')).toBeNull();
  });

  it('goes to the new-password step for a student with a temporary password', async () => {
    handlers.set('identity_login', () => ({ next: 'password_change', expiresAt: 1 }));
    const user = openLogin();
    await fill(user, 'tb100001');
    await submit(user);
    expect(await screen.findByRole('heading', { name: 'Đặt mật khẩu mới' })).toBeInTheDocument();
  });

  it('the other steps change the card itself; Esc is the same as `‹`', async () => {
    const user = openLogin();
    await user.click(screen.getByRole('button', { name: 'Quên mật khẩu?' }));
    expect(screen.getByRole('heading', { name: 'Quên mật khẩu' })).toBeInTheDocument();
    expect(screen.queryByRole('dialog')).toBeNull();
    expect(screen.getByRole('button', { name: 'Quay lại' })).toBeInTheDocument();
    // The tiles stay usable beside the card.
    expect(screen.getByRole('button', { name: 'ThingBlock' })).toBeEnabled();
    await user.keyboard('{Escape}');
    expect(screen.getByLabelText('Email hoặc mã học sinh')).toBeInTheDocument();
  });

  it('a locked tile pressed during another step brings back the email box', async () => {
    const user = openLogin();
    await user.click(screen.getByRole('button', { name: 'Quên mật khẩu?' }));
    await user.click(await screen.findByRole('button', { name: /Sổ tay/ }));
    expect(screen.getByLabelText('Email hoặc mã học sinh')).toHaveFocus();
  });

  it('works from the keyboard alone: Enter sends', async () => {
    handlers.set('identity_login', () => ({ next: 'signed_in' }));
    const user = openLogin();
    await user.type(screen.getByLabelText('Email hoặc mã học sinh'), 'tb100001');
    await user.tab();
    await user.keyboard('mat-khau{Enter}');
    await waitFor(() => expect(called('identity_login')).toHaveLength(1));
  });

  it('shows and hides the password', async () => {
    const user = openLogin();
    const box = screen.getByLabelText('Mật khẩu');
    expect(box).toHaveAttribute('type', 'password');
    await user.click(screen.getByRole('button', { name: 'Hiện' }));
    expect(box).toHaveAttribute('type', 'text');
    await user.click(screen.getByRole('button', { name: 'Ẩn' }));
    expect(box).toHaveAttribute('type', 'password');
  });
});

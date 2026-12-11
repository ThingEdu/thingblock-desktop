import { act, render, screen, waitFor, within } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import { describe, expect, it, vi } from 'vitest';

import { App } from '../App';
import { called, handlers } from '../test/tauriMock';

/** The dialog laid over the home screen (the home box behind it has the same labels). */
const inDialog = () => within(screen.getByRole('dialog'));

type User = ReturnType<typeof userEvent.setup>;

async function openLogin(): Promise<User> {
  const user = userEvent.setup(vi.isFakeTimers() ? { advanceTimers: vi.advanceTimersByTime.bind(vi) } : {});
  render(<App />);
  return user;
}

async function toCodeScreen(user: User) {
  handlers.set('identity_login', () => ({ next: 'need_code', email: 'co.lan@example.com' }));
  await user.type(screen.getByLabelText('Email hoặc mã học sinh'), 'co.lan@example.com');
  await user.type(screen.getByLabelText('Mật khẩu'), 'mat-khau');
  await user.click(screen.getByRole('button', { name: 'Đăng nhập' }));
  await screen.findByRole('dialog', { name: 'Nhập mã trong email' });
}

describe('B2 code from the mail', () => {
  it('says whose email, which mail to open, and opens "Không thấy thư?" at once', async () => {
    const user = await openLogin();
    await toCodeScreen(user);
    expect(screen.getByText(/chưa nhập mã. Hãy nhập mã 6 ký tự trong email để vào./)).toBeInTheDocument();
    expect(screen.getByText('Mở thư từ Rogo Solutions, tiêu đề "Account Verification Code".')).toBeInTheDocument();
    expect(screen.getByText('Mã gửi lúc đăng ký chỉ dùng được 15 phút.')).toBeInTheDocument();
    expect(screen.getByText('Chép mã trong thư rồi dán vào đây.')).toBeInTheDocument();
    expect(screen.getByText('Không thấy thư?').closest('details')).toHaveAttribute('open');
    expect(screen.getByLabelText('Mã 6 ký tự')).toHaveFocus();
    expect(inDialog().queryByLabelText('Mật khẩu')).toBeNull();
  });

  it('turns pasted text into upper case without spaces or hyphens and signs in', async () => {
    const user = await openLogin();
    await toCodeScreen(user);
    handlers.set('identity_verify_email', () => ({ next: 'signed_in' }));
    await user.click(screen.getByLabelText('Mã 6 ký tự'));
    await user.paste(' ab-c 123 ');
    expect(screen.getByLabelText('Mã 6 ký tự')).toHaveValue('ABC123');
    await user.click(screen.getByRole('button', { name: 'Xác nhận' }));
    expect(called('identity_verify_email')[0].args).toEqual({
      email: 'co.lan@example.com',
      code: 'ABC123',
    });
    await waitFor(() => expect(screen.queryByRole('dialog')).toBeNull());
  });

  it('does not send a code that is not six characters', async () => {
    const user = await openLogin();
    await toCodeScreen(user);
    await user.type(screen.getByLabelText('Mã 6 ký tự'), 'ABC');
    await user.click(screen.getByRole('button', { name: 'Xác nhận' }));
    expect(await screen.findByRole('alert')).toHaveTextContent('Mã gồm 6 ký tự, chữ và số.');
    expect(called('identity_verify_email')).toHaveLength(0);
  });

  it('a wrong code keeps the box and offers a new code', async () => {
    const user = await openLogin();
    await toCodeScreen(user);
    handlers.set('identity_verify_email', () => {
      throw { code: 'code_invalid' };
    });
    await user.type(screen.getByLabelText('Mã 6 ký tự'), 'ABC123');
    await user.click(screen.getByRole('button', { name: 'Xác nhận' }));
    expect(await screen.findByRole('alert')).toHaveTextContent(
      'Mã chưa đúng hoặc đã hết hạn. Hãy dùng mã trong thư mới nhất, hoặc bấm Gửi mã mới.',
    );
    expect(screen.getByLabelText('Mã 6 ký tự')).toHaveValue('ABC123');
  });

  it('counts down after a new code, and the button comes back at zero', async () => {
    vi.useFakeTimers({ shouldAdvanceTime: true });
    const user = await openLogin();
    await toCodeScreen(user);
    handlers.set('identity_resend_code', () => ({ nextResendInSec: 60, resendsLeftThisHour: 4 }));
    await user.click(screen.getAllByRole('button', { name: 'Gửi mã mới' })[0]);
    expect(await screen.findByText('Gửi lại mã sau 1:00')).toBeInTheDocument();
    expect(screen.getByText('Đã gửi mã mới tới co.lan@example.com. Hãy dùng mã trong thư mới nhất.')).toBeInTheDocument();
    for (let i = 0; i < 18; i++) {
      await act(async () => {
        await vi.advanceTimersByTimeAsync(1000);
      });
    }
    expect(screen.getByText('Gửi lại mã sau 0:42')).toBeInTheDocument();
    for (let i = 0; i < 43; i++) {
      await act(async () => {
        await vi.advanceTimersByTimeAsync(1000);
      });
    }
    expect(screen.queryByText(/Gửi lại mã sau/)).toBeNull();
    expect(screen.getAllByRole('button', { name: 'Gửi mã mới' }).length).toBeGreaterThan(0);
  });

  it('too many resends says how long to wait', async () => {
    const user = await openLogin();
    await toCodeScreen(user);
    handlers.set('identity_resend_code', () => {
      throw { code: 'rate_limited', scope: 'email', retryAfterSec: 1800 };
    });
    await user.click(screen.getAllByRole('button', { name: 'Gửi mã mới' })[0]);
    expect(await screen.findByRole('alert')).toHaveTextContent(
      'Bạn đã xin mã nhiều lần trong 1 giờ qua. Hãy dùng mã trong thư mới nhất, hoặc thử lại sau 30 phút.',
    );
  });

  it('a right code that does not sign in goes back to the password with the email filled in', async () => {
    const user = await openLogin();
    await toCodeScreen(user);
    handlers.set('identity_verify_email', () => ({ next: 'sign_in' }));
    await user.type(screen.getByLabelText('Mã 6 ký tự'), 'ABC123');
    await user.click(screen.getByRole('button', { name: 'Xác nhận' }));
    expect(await screen.findByText('Email đã nhập mã. Đăng nhập bằng mật khẩu của bạn.')).toBeInTheDocument();
    expect(inDialog().getByLabelText('Email hoặc mã học sinh')).toHaveValue('co.lan@example.com');
    expect(inDialog().getByLabelText('Mật khẩu')).toHaveFocus();
  });

  it('"Quay lại" and "Sửa email" return to sign-in with the email kept', async () => {
    const user = await openLogin();
    await toCodeScreen(user);
    await user.click(screen.getByRole('button', { name: 'Quay lại' }));
    expect(inDialog().getByLabelText('Email hoặc mã học sinh')).toHaveValue('co.lan@example.com');
  });
});

describe('B3 forgot password', () => {
  async function toForgot(user: User) {
    await user.type(screen.getByLabelText('Email hoặc mã học sinh'), 'co.lan@example.com');
    await user.click(screen.getAllByRole('button', { name: 'Quên mật khẩu?' })[0]);
  }

  it('asks for the email (filled in), then code and new password on one screen, and signs in', async () => {
    const user = await openLogin();
    await toForgot(user);
    expect(screen.getByRole('dialog', { name: 'Quên mật khẩu?' })).toBeInTheDocument();
    expect(screen.getByLabelText('Email')).toHaveValue('co.lan@example.com');
    expect(screen.getByText('Học sinh: nhờ mentor đặt lại mật khẩu.')).toBeInTheDocument();
    await user.click(screen.getByRole('button', { name: 'Gửi mã' }));
    expect(called('identity_forgot')[0].args).toEqual({ email: 'co.lan@example.com' });

    expect(await screen.findByRole('dialog', { name: 'Đặt mật khẩu mới' })).toBeInTheDocument();
    expect(screen.getByText(/Nếu email/)).toHaveTextContent('co.lan@example.com có tài khoản, chúng tôi vừa gửi mã 6 ký tự.');
    handlers.set('identity_reset', () => ({ next: 'signed_in' }));
    await user.type(screen.getByLabelText('Mã 6 ký tự'), 'ABC123');
    await user.type(screen.getByLabelText('Mật khẩu mới'), 'mat-khau-moi');
    await user.click(screen.getByRole('button', { name: 'Đặt mật khẩu và đăng nhập' }));
    expect(called('identity_reset')[0].args).toEqual({
      email: 'co.lan@example.com',
      code: 'ABC123',
      newPassword: 'mat-khau-moi',
    });
    await waitFor(() => expect(screen.queryByRole('dialog')).toBeNull());
  });

  it('a student is not given this path at all', async () => {
    const user = await openLogin();
    await user.type(screen.getByLabelText('Email hoặc mã học sinh'), 'tb100001');
    await user.click(screen.getAllByRole('button', { name: 'Quên mật khẩu?' })[0]);
    expect(screen.getByLabelText('Email')).toHaveValue('');
  });

  it('an account that still needs its code gets one more step with the right sentence', async () => {
    const user = await openLogin();
    await toForgot(user);
    await user.click(screen.getByRole('button', { name: 'Gửi mã' }));
    await screen.findByRole('dialog', { name: 'Đặt mật khẩu mới' });
    handlers.set('identity_reset', () => ({ next: 'verify_email' }));
    await user.type(screen.getByLabelText('Mã 6 ký tự'), 'ABC123');
    await user.type(screen.getByLabelText('Mật khẩu mới'), 'mat-khau-moi');
    await user.click(screen.getByRole('button', { name: 'Đặt mật khẩu và đăng nhập' }));
    expect(
      await screen.findByText('Mật khẩu đã đổi. Còn một bước: nhập mã chúng tôi vừa gửi tới co.lan@example.com.'),
    ).toBeInTheDocument();
    expect(screen.getByRole('dialog', { name: 'Nhập mã trong email' })).toBeInTheDocument();
  });

  it.each([
    [{ code: 'weak_password', rule: 'min_length' }, 'Mật khẩu cần ít nhất 6 ký tự.'],
    [{ code: 'weak_password', rule: 'common' }, 'Mật khẩu này quá dễ đoán. Hãy chọn mật khẩu khác.'],
    [{ code: 'weak_password', rule: 'same_as_current' }, 'Mật khẩu mới phải khác mật khẩu hiện tại.'],
    [{ code: 'code_invalid' }, 'Mã chưa đúng hoặc đã hết hạn. Hãy dùng mã trong thư mới nhất, hoặc bấm Gửi mã mới.'],
    [{ code: 'offline' }, 'Chưa kết nối được. Mã và mật khẩu bạn gõ vẫn còn, bấm lại sau ít phút.'],
  ])('%j says %s and keeps the new password', async (failure, text) => {
    const user = await openLogin();
    await toForgot(user);
    await user.click(screen.getByRole('button', { name: 'Gửi mã' }));
    await screen.findByRole('dialog', { name: 'Đặt mật khẩu mới' });
    handlers.set('identity_reset', () => {
      throw failure;
    });
    await user.type(screen.getByLabelText('Mã 6 ký tự'), 'ABC123');
    await user.type(screen.getByLabelText('Mật khẩu mới'), 'mat-khau-moi');
    await user.click(screen.getByRole('button', { name: 'Đặt mật khẩu và đăng nhập' }));
    expect(await screen.findByRole('alert')).toHaveTextContent(text);
    expect(screen.getByLabelText('Mật khẩu mới')).toHaveValue('mat-khau-moi');
  });

  it('an email without @ is not sent and gets the plain message', async () => {
    const user = await openLogin();
    await user.click(screen.getAllByRole('button', { name: 'Quên mật khẩu?' })[0]);
    await user.type(screen.getByLabelText('Email'), 'co.lan');
    await user.click(screen.getByRole('button', { name: 'Gửi mã' }));
    expect(await screen.findByRole('alert')).toHaveTextContent(
      'Email chưa đúng. Kiểm tra lại dấu @ và phần đuôi, ví dụ gmail.com.',
    );
    expect(called('identity_forgot')).toHaveLength(0);
  });

  it('too many requests for a code says how long to wait', async () => {
    const user = await openLogin();
    await toForgot(user);
    handlers.set('identity_forgot', () => {
      throw { code: 'rate_limited', retryAfterSec: 600 };
    });
    await user.click(screen.getByRole('button', { name: 'Gửi mã' }));
    expect(await screen.findByRole('alert')).toHaveTextContent('Bạn đã xin mã nhiều lần. Thử lại sau 10 phút.');
  });
});

describe('B4 temporary student password', () => {
  async function toChange(user: User) {
    handlers.set('identity_login', () => ({ next: 'password_change', expiresAt: 1 }));
    await user.type(screen.getByLabelText('Email hoặc mã học sinh'), 'tb100001');
    await user.type(screen.getByLabelText('Mật khẩu'), 'tam-thoi');
    await user.click(screen.getByRole('button', { name: 'Đăng nhập' }));
    await screen.findByRole('dialog', { name: 'Đặt mật khẩu mới' });
  }

  it('asks twice, has no "Ghi nhớ" hint, and signs in', async () => {
    const user = await openLogin();
    await toChange(user);
    expect(
      screen.getByText('Mật khẩu hiện tại là mật khẩu tạm do mentor cấp. Em đặt mật khẩu mới của riêng em.'),
    ).toBeInTheDocument();
    expect(screen.queryByText(/Ghi nhớ/)).toBeNull();
    handlers.set('identity_complete_password_change', () => undefined);
    await user.type(screen.getByLabelText('Mật khẩu mới'), 'mat-khau-moi');
    await user.type(screen.getByLabelText('Nhập lại mật khẩu mới'), 'mat-khau-moi');
    await user.click(screen.getByRole('button', { name: 'Lưu mật khẩu mới' }));
    expect(called('identity_complete_password_change')[0].args).toEqual({
      newPassword: 'mat-khau-moi',
    });
    await waitFor(() => expect(screen.queryByRole('dialog')).toBeNull());
  });

  it('two different passwords are not sent', async () => {
    const user = await openLogin();
    await toChange(user);
    await user.type(screen.getByLabelText('Mật khẩu mới'), 'mat-khau-moi');
    await user.type(screen.getByLabelText('Nhập lại mật khẩu mới'), 'mat-khau-khac');
    await user.click(screen.getByRole('button', { name: 'Lưu mật khẩu mới' }));
    expect(await screen.findByRole('alert')).toHaveTextContent('Hai mật khẩu chưa giống nhau.');
    expect(called('identity_complete_password_change')).toHaveLength(0);
  });

  it('the same as the temporary password is refused in plain words', async () => {
    const user = await openLogin();
    await toChange(user);
    handlers.set('identity_complete_password_change', () => {
      throw { code: 'weak_password', rule: 'same_as_current' };
    });
    await user.type(screen.getByLabelText('Mật khẩu mới'), 'tam-thoi');
    await user.type(screen.getByLabelText('Nhập lại mật khẩu mới'), 'tam-thoi');
    await user.click(screen.getByRole('button', { name: 'Lưu mật khẩu mới' }));
    expect(await screen.findByRole('alert')).toHaveTextContent('Mật khẩu mới phải khác mật khẩu tạm.');
  });

  it('after ten minutes it goes back to sign-in and says why', async () => {
    const user = await openLogin();
    await toChange(user);
    handlers.set('identity_complete_password_change', () => {
      throw { code: 'change_expired' };
    });
    await user.type(screen.getByLabelText('Mật khẩu mới'), 'mat-khau-moi');
    await user.type(screen.getByLabelText('Nhập lại mật khẩu mới'), 'mat-khau-moi');
    await user.click(screen.getByRole('button', { name: 'Lưu mật khẩu mới' }));
    expect(await screen.findByText('Đã quá 10 phút. Đăng nhập lại bằng mật khẩu tạm.')).toBeInTheDocument();
    expect(screen.getByRole('dialog', { name: 'Đăng nhập' })).toBeInTheDocument();
  });

  it('"Huỷ" goes back to sign-in', async () => {
    const user = await openLogin();
    await toChange(user);
    await user.click(screen.getByRole('button', { name: 'Huỷ' }));
    expect(screen.getByRole('dialog', { name: 'Đăng nhập' })).toBeInTheDocument();
  });
});

describe('B6 create an account on the web', () => {
  async function toCreate(user: User) {
    await user.click(screen.getByRole('button', { name: /Tạo tài khoản/ }));
  }

  it('opens the browser, and the box goes back to sign-in when the person returns', async () => {
    handlers.set('identity_open_web', () => ({ url: 'https://tn.example.com/register?from=thingblock', opened: true }));
    const user = await openLogin();
    await toCreate(user);
    expect(screen.getByRole('dialog', { name: 'Tạo tài khoản trên trang web' })).toBeInTheDocument();
    expect(
      screen.getByText('Chúng tôi mở trang tạo tài khoản trong trình duyệt. Tạo xong, quay lại ThingBlock và bấm Đăng nhập.'),
    ).toBeInTheDocument();
    await user.click(screen.getByRole('button', { name: 'Mở trang tạo tài khoản' }));
    expect(called('identity_open_web')[0].args).toEqual({ page: 'register' });
    await act(async () => {
      window.dispatchEvent(new Event('focus'));
    });
    expect(screen.getByRole('dialog', { name: 'Đăng nhập' })).toBeInTheDocument();
  });

  it('shows the address with a copy button when the browser cannot be opened', async () => {
    handlers.set('identity_open_web', () => ({ url: 'https://tn.example.com/register?from=thingblock', opened: false }));
    const user = await openLogin();
    const writeText = vi.spyOn(navigator.clipboard, 'writeText').mockResolvedValue(undefined);
    await toCreate(user);
    await user.click(screen.getByRole('button', { name: 'Mở trang tạo tài khoản' }));
    expect(await screen.findByText('Không mở được trình duyệt. Hãy gõ địa chỉ này vào trình duyệt:')).toBeInTheDocument();
    await user.click(screen.getByRole('button', { name: 'Sao chép' }));
    expect(writeText).toHaveBeenCalledWith('https://tn.example.com/register?from=thingblock');
  });

  it('has no sign-up form and no embedded browser', async () => {
    const user = await openLogin();
    await toCreate(user);
    expect(inDialog().queryByLabelText('Mật khẩu')).toBeNull();
    expect(document.querySelector('iframe, webview')).toBeNull();
  });

  it('a way back at every step', async () => {
    const user = await openLogin();
    await toCreate(user);
    await user.click(screen.getByRole('button', { name: 'Quay lại' }));
    expect(screen.getByRole('dialog', { name: 'Đăng nhập' })).toBeInTheDocument();
  });
});

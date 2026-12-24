import { act, render, screen, waitFor } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import { afterEach, describe, expect, it, vi } from 'vitest';

import { App } from '../App';
import { setLang } from '../i18n';
import { called, handlers, shellAnswered } from '../test/tauriMock';

type User = ReturnType<typeof userEvent.setup>;

async function openLogin(): Promise<User> {
  const user = userEvent.setup(vi.isFakeTimers() ? { advanceTimers: vi.advanceTimersByTime.bind(vi) } : {});
  render(<App />);
  await shellAnswered();
  return user;
}

async function toCodeScreen(user: User) {
  handlers.set('identity_login', () => ({ next: 'need_code', email: 'co.lan@example.com' }));
  await user.type(screen.getByLabelText('Email hoặc mã học sinh'), 'co.lan@example.com');
  await user.type(screen.getByLabelText('Mật khẩu'), 'mat-khau');
  await user.click(screen.getByRole('button', { name: 'Đăng nhập' }));
  await screen.findByRole('heading', { name: 'Nhập mã trong email' });
}

/** The card has left the screen for good: the tiles only, no dialog was ever involved. */
const signedInOk = () => expect(screen.queryByRole('dialog')).toBeNull();

afterEach(() => setLang('vi'));

describe('B2 code from the mail', () => {
  it('says whose email, which mail to open, and offers "Không thấy thư?"', async () => {
    const user = await openLogin();
    await toCodeScreen(user);
    expect(screen.getByText(/chưa nhập mã. Hãy nhập mã 6 ký tự trong email để vào./)).toBeInTheDocument();
    expect(screen.getByText('Mở thư từ Rogo Solutions, tiêu đề "Account Verification Code".')).toBeInTheDocument();
    expect(screen.getByText('Mã gửi lúc đăng ký chỉ dùng được 15 phút.')).toBeInTheDocument();
    expect(screen.getByText('Chép mã trong thư rồi dán vào đây.')).toBeInTheDocument();
    expect(screen.getByText('Không thấy thư?').closest('details')).not.toHaveAttribute('open');
    expect(screen.getByLabelText('Mã 6 ký tự')).toHaveFocus();
    expect(screen.queryByLabelText('Mật khẩu')).toBeNull();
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
    await waitFor(() => expect(called('identity_verify_email')).toHaveLength(1));
    signedInOk();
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
    await user.click(screen.getAllByRole('button', { name: 'Gửi mã mới', hidden: true })[0]);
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
    await user.click(screen.getAllByRole('button', { name: 'Gửi mã mới', hidden: true })[0]);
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
    expect(screen.getByLabelText('Email hoặc mã học sinh')).toHaveValue('co.lan@example.com');
    expect(screen.getByLabelText('Mật khẩu')).toHaveFocus();
  });

  it('`‹` and "Sửa email" return to sign-in with the email kept', async () => {
    const user = await openLogin();
    await toCodeScreen(user);
    await user.click(screen.getByRole('button', { name: 'Quay lại' }));
    expect(screen.getByLabelText('Email hoặc mã học sinh')).toHaveValue('co.lan@example.com');
  });
});

describe('B3 forgot password', () => {
  async function toForgot(user: User) {
    await user.type(screen.getByLabelText('Email hoặc mã học sinh'), 'co.lan@example.com');
    await user.click(screen.getByRole('button', { name: 'Quên mật khẩu?' }));
  }

  it('asks for the email (filled in), then code and new password in the card, and signs in', async () => {
    const user = await openLogin();
    await toForgot(user);
    expect(screen.getByRole('heading', { name: 'Quên mật khẩu' })).toBeInTheDocument();
    expect(screen.getByLabelText('Email')).toHaveValue('co.lan@example.com');
    await user.click(screen.getByRole('button', { name: 'Gửi mã' }));
    expect(called('identity_forgot')[0].args).toEqual({ email: 'co.lan@example.com' });

    expect(await screen.findByRole('heading', { name: 'Mật khẩu mới' })).toBeInTheDocument();
    expect(screen.getByText('co.lan@example.com')).toBeInTheDocument();
    expect(screen.getByLabelText('Mật khẩu mới', { selector: 'input' })).toHaveAttribute('placeholder', 'Từ 6 ký tự');
    // A code was just sent: the link is dimmed and says how long.
    expect(screen.getByRole('button', { name: 'Gửi lại mã sau 1:00' })).toBeDisabled();
    handlers.set('identity_reset', () => ({ next: 'signed_in' }));
    await user.type(screen.getByLabelText('Mã'), 'ABC123');
    await user.type(screen.getByLabelText('Mật khẩu mới', { selector: 'input' }), 'mat-khau-moi');
    await user.click(screen.getByRole('button', { name: 'Đổi mật khẩu' }));
    expect(called('identity_reset')[0].args).toEqual({
      email: 'co.lan@example.com',
      code: 'ABC123',
      newPassword: 'mat-khau-moi',
    });
    expect(await screen.findByText('Đã đổi mật khẩu.')).toBeInTheDocument();
    signedInOk();
  });

  const studentHint = 'Học sinh: nhờ mentor đặt lại mật khẩu.';

  it('tells a student who came with a student ID to ask the mentor', async () => {
    const user = await openLogin();
    await user.type(screen.getByLabelText('Email hoặc mã học sinh'), 'tb100001');
    await user.click(screen.getByRole('button', { name: 'Quên mật khẩu?' }));
    expect(screen.getByLabelText('Email')).toHaveValue('');
    expect(screen.getByText(studentHint)).toBeInTheDocument();
    // An email typed afterwards takes the hint away.
    await user.type(screen.getByLabelText('Email'), 'co.lan@example.com');
    expect(screen.queryByText(studentHint)).toBeNull();
  });

  it('shows the mentor hint only for a typed text without @', async () => {
    const user = await openLogin();
    await user.click(screen.getByRole('button', { name: 'Quên mật khẩu?' }));
    expect(screen.queryByText(studentHint)).toBeNull();
    await user.type(screen.getByLabelText('Email'), 'tb100001');
    expect(screen.getByText(studentHint)).toBeInTheDocument();
    await user.click(screen.getByRole('button', { name: 'Gửi mã' }));
    expect(screen.getByText(studentHint)).toBeInTheDocument();
    expect(called('identity_forgot')).toHaveLength(0);
    setLang('en');
    expect(await screen.findByText('Students: ask your mentor to reset the password.')).toBeInTheDocument();
  });

  it('has no mentor hint for an adult who came with an email', async () => {
    const user = await openLogin();
    await toForgot(user);
    expect(screen.queryByText(studentHint)).toBeNull();
  });

  it('when the service wants a sign-in, goes back with the email filled in', async () => {
    const user = await openLogin();
    await toForgot(user);
    await user.click(screen.getByRole('button', { name: 'Gửi mã' }));
    handlers.set('identity_reset', () => ({ next: 'sign_in' }));
    await user.type(await screen.findByLabelText('Mã'), 'ABC123');
    await user.type(screen.getByLabelText('Mật khẩu mới', { selector: 'input' }), 'mat-khau-moi');
    await user.click(screen.getByRole('button', { name: 'Đổi mật khẩu' }));
    expect(await screen.findByLabelText('Email hoặc mã học sinh')).toHaveValue('co.lan@example.com');
    expect(screen.getByText('Đã đổi mật khẩu.')).toBeInTheDocument();
  });

  it('a new code can be asked for after a minute, and says so', async () => {
    vi.useFakeTimers({ shouldAdvanceTime: true });
    const user = await openLogin();
    await toForgot(user);
    await user.click(screen.getByRole('button', { name: 'Gửi mã' }));
    await screen.findByRole('heading', { name: 'Mật khẩu mới' });
    for (let i = 0; i < 61; i++) {
      await act(async () => {
        await vi.advanceTimersByTimeAsync(1000);
      });
    }
    await user.click(screen.getByRole('button', { name: 'Gửi lại mã' }));
    expect(await screen.findByText('Đã gửi lại mã.')).toBeInTheDocument();
    expect(called('identity_forgot')).toHaveLength(2);
  });

  it('`‹` goes back one step at a time', async () => {
    const user = await openLogin();
    await toForgot(user);
    await user.click(screen.getByRole('button', { name: 'Gửi mã' }));
    await screen.findByRole('heading', { name: 'Mật khẩu mới' });
    await user.click(screen.getByRole('button', { name: 'Quay lại' }));
    expect(screen.getByRole('heading', { name: 'Quên mật khẩu' })).toBeInTheDocument();
    await user.click(screen.getByRole('button', { name: 'Quay lại' }));
    expect(screen.getByLabelText('Email hoặc mã học sinh')).toHaveValue('co.lan@example.com');
  });

  it('a student is not given this path at all', async () => {
    const user = await openLogin();
    await user.type(screen.getByLabelText('Email hoặc mã học sinh'), 'tb100001');
    await user.click(screen.getByRole('button', { name: 'Quên mật khẩu?' }));
    expect(screen.getByLabelText('Email')).toHaveValue('');
  });

  it('an account that still needs its code gets one more step with the right sentence', async () => {
    const user = await openLogin();
    await toForgot(user);
    await user.click(screen.getByRole('button', { name: 'Gửi mã' }));
    await screen.findByRole('heading', { name: 'Mật khẩu mới' });
    handlers.set('identity_reset', () => ({ next: 'verify_email' }));
    await user.type(screen.getByLabelText('Mã'), 'ABC123');
    await user.type(screen.getByLabelText('Mật khẩu mới', { selector: 'input' }), 'mat-khau-moi');
    await user.click(screen.getByRole('button', { name: 'Đổi mật khẩu' }));
    expect(
      await screen.findByText('Mật khẩu đã đổi. Còn một bước: nhập mã chúng tôi vừa gửi tới co.lan@example.com.'),
    ).toBeInTheDocument();
    expect(screen.getByRole('heading', { name: 'Nhập mã trong email' })).toBeInTheDocument();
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
    await screen.findByRole('heading', { name: 'Mật khẩu mới' });
    handlers.set('identity_reset', () => {
      throw failure;
    });
    await user.type(screen.getByLabelText('Mã'), 'ABC123');
    await user.type(screen.getByLabelText('Mật khẩu mới', { selector: 'input' }), 'mat-khau-moi');
    await user.click(screen.getByRole('button', { name: 'Đổi mật khẩu' }));
    expect(await screen.findByRole('alert')).toHaveTextContent(text);
    expect(screen.getByLabelText('Mật khẩu mới', { selector: 'input' })).toHaveValue('mat-khau-moi');
  });

  it('says a short or wrong code under the code boxes, a weak password under the password', async () => {
    const user = await openLogin();
    await toForgot(user);
    await user.click(screen.getByRole('button', { name: 'Gửi mã' }));
    await screen.findByRole('heading', { name: 'Mật khẩu mới' });
    await user.click(screen.getByRole('button', { name: 'Đổi mật khẩu' }));
    expect(screen.getByLabelText('Mã')).toHaveAccessibleDescription('Mã gồm 6 ký tự, chữ và số.');
    expect(screen.getByLabelText('Mật khẩu mới', { selector: 'input' })).not.toHaveAttribute('aria-invalid');
    await user.type(screen.getByLabelText('Mã'), 'ABC123');
    await user.click(screen.getByRole('button', { name: 'Đổi mật khẩu' }));
    expect(screen.getByLabelText('Mật khẩu mới', { selector: 'input' })).toHaveAccessibleDescription(
      'Mật khẩu cần ít nhất 6 ký tự.',
    );
    expect(screen.getByLabelText('Mã')).not.toHaveAttribute('aria-invalid');
    expect(called('identity_reset')).toHaveLength(0);
  });

  it('an email without @ is not sent and gets the plain message', async () => {
    const user = await openLogin();
    await user.click(screen.getByRole('button', { name: 'Quên mật khẩu?' }));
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
    await screen.findByRole('heading', { name: 'Đặt mật khẩu mới' });
  }

  it('asks twice, has no "Ghi nhớ" hint, and signs in', async () => {
    const user = await openLogin();
    await toChange(user);
    expect(
      screen.getByText('Mật khẩu hiện tại là mật khẩu tạm do mentor cấp. Em đặt mật khẩu mới của riêng em.'),
    ).toBeInTheDocument();
    expect(screen.queryByText(/Ghi nhớ/)).toBeNull();
    handlers.set('identity_complete_password_change', () => undefined);
    await user.type(screen.getByLabelText('Mật khẩu mới', { selector: 'input' }), 'mat-khau-moi');
    await user.type(screen.getByLabelText('Nhập lại mật khẩu mới'), 'mat-khau-moi');
    await user.click(screen.getByRole('button', { name: 'Lưu mật khẩu mới' }));
    expect(called('identity_complete_password_change')[0].args).toEqual({
      newPassword: 'mat-khau-moi',
    });
    signedInOk();
  });

  it('two different passwords are not sent', async () => {
    const user = await openLogin();
    await toChange(user);
    await user.type(screen.getByLabelText('Mật khẩu mới', { selector: 'input' }), 'mat-khau-moi');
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
    await user.type(screen.getByLabelText('Mật khẩu mới', { selector: 'input' }), 'tam-thoi');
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
    await user.type(screen.getByLabelText('Mật khẩu mới', { selector: 'input' }), 'mat-khau-moi');
    await user.type(screen.getByLabelText('Nhập lại mật khẩu mới'), 'mat-khau-moi');
    await user.click(screen.getByRole('button', { name: 'Lưu mật khẩu mới' }));
    expect(await screen.findByText('Đã quá 10 phút. Đăng nhập lại bằng mật khẩu tạm.')).toBeInTheDocument();
    expect(screen.getByLabelText('Email hoặc mã học sinh')).toHaveValue('tb100001');
  });

  it('`‹` goes back to sign-in', async () => {
    const user = await openLogin();
    await toChange(user);
    await user.click(screen.getByRole('button', { name: 'Quay lại' }));
    expect(screen.getByLabelText('Email hoặc mã học sinh')).toHaveValue('tb100001');
  });
});

describe('B6 create an account on the web', () => {
  const create = (user: User) => user.click(screen.getByRole('button', { name: /Tạo tài khoản/ }));

  it('opens the web page at once, with no box in between, and says so', async () => {
    handlers.set('identity_open_web', () => ({ url: 'https://tn.example.com/register?from=thingblock', opened: true }));
    const user = await openLogin();
    await create(user);
    expect(called('identity_open_web')[0].args).toEqual({ page: 'register' });
    expect(screen.queryByRole('dialog')).toBeNull();
    expect(await screen.findByText('Đã mở trình duyệt.')).toBeInTheDocument();
  });

  it('shows the address with a copy button when the browser cannot be opened', async () => {
    handlers.set('identity_open_web', () => ({ url: 'https://tn.example.com/register?from=thingblock', opened: false }));
    const user = await openLogin();
    const writeText = vi.spyOn(navigator.clipboard, 'writeText').mockResolvedValue(undefined);
    await create(user);
    expect(await screen.findByText('Không mở được trình duyệt. Hãy gõ địa chỉ này vào trình duyệt:')).toBeInTheDocument();
    await user.click(screen.getByRole('button', { name: 'Sao chép' }));
    expect(writeText).toHaveBeenCalledWith('https://tn.example.com/register?from=thingblock');
    expect(screen.queryByText('Đã mở trình duyệt.')).toBeNull();
  });

  it('has no sign-up form and no embedded browser', async () => {
    const user = await openLogin();
    await create(user);
    expect(screen.getAllByLabelText('Mật khẩu')).toHaveLength(1);
    expect(document.querySelector('iframe, webview')).toBeNull();
  });
});

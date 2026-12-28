import { act, render, screen, waitFor, within } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import { afterEach, describe, expect, it } from 'vitest';

import { App } from '../App';
import { setLang } from '../i18n';
import { called, emit, handlers, listenMock, shellAnswered } from '../test/tauriMock';

// The language is module state: one test switches it.
afterEach(() => setLang('vi'));

const signedIn = (extra: object = {}) => ({
  state: 'signed_in',
  sub: 'tu_1',
  kind: 'adult',
  displayName: 'Cô Lan',
  email: 'co.lan@example.com',
  remembered: true,
  ...extra,
});

async function openAccount(extra: object = {}, editorOpen = false) {
  handlers.set('identity_state', () => signedIn(extra));
  handlers.set('editor_is_open', () => editorOpen);
  const view = render(<App />);
  await shellAnswered();
  await userEvent.click(await screen.findByRole('button', { name: 'Tài khoản' }));
  await waitFor(() => expect(called('editor_is_open')).toHaveLength(1));
  return view;
}

const askSignOut = async () => {
  await userEvent.click(screen.getByRole('button', { name: 'Đăng xuất' }));
  return screen.getByRole('alertdialog', { name: 'Đăng xuất?' });
};

describe('account screen', () => {
  it('shows who, the email, the two languages, the short version number and Đăng xuất', async () => {
    await openAccount();
    expect(screen.getByRole('heading', { level: 1, name: 'Tài khoản' })).toBeInTheDocument();
    expect(within(screen.getByRole('main')).getByText('Cô Lan')).toBeInTheDocument();
    expect(screen.getByText('co.lan@example.com')).toBeInTheDocument();
    expect(screen.getByRole('radio', { name: 'Tiếng Việt' })).toBeChecked();
    expect(await screen.findByText('9.8.7')).toBeInTheDocument();
    expect(screen.getByRole('button', { name: 'Đăng xuất' })).toBeInTheDocument();
    expect(document.querySelectorAll('.te-account > .te-setting')).toHaveLength(4);
    expect(screen.queryByText('Lần sau sẽ cần đăng nhập lại.')).toBeNull();
    await userEvent.click(screen.getByRole('radio', { name: 'English' }));
    expect(screen.getByRole('button', { name: 'Sign out' })).toBeInTheDocument();
    expect(called('home_language').at(-1)?.args).toEqual({ lang: 'en' });
  });

  it('has no email line when there is none', async () => {
    await openAccount({ email: null });
    expect(document.querySelector('.te-setting-text small')).toBeNull();
  });

  it('says, quietly, that the sign-in is not kept when the Keychain refused', async () => {
    await openAccount({ remembered: false });
    expect(screen.getByText('Lần sau sẽ cần đăng nhập lại.')).toBeInTheDocument();
  });

  it('the sidebar and Esc both lead back home', async () => {
    await openAccount();
    await userEvent.click(screen.getByRole('button', { name: 'Trang chủ' }));
    await userEvent.click(screen.getByRole('button', { name: 'Tài khoản' }));
    await userEvent.keyboard('{Escape}');
    expect(screen.getByRole('heading', { name: 'Sản phẩm' })).toBeInTheDocument();
  });

  it('follows changes the shell reports', async () => {
    render(<App />);
    await shellAnswered();
    await waitFor(() => expect(listenMock).toHaveBeenCalledWith('identity://changed', expect.any(Function)));
    await act(async () => emit('identity://changed', signedIn({ displayName: 'Em Bi', kind: 'student' })));
    expect(screen.getByRole('button', { name: 'Tài khoản' })).toHaveTextContent('E');
    await act(async () => emit('identity://changed', { state: 'guest', remembered: false }));
    expect(screen.getByLabelText('Mật khẩu')).toBeInTheDocument();
  });
});

describe('B5 sign out', () => {
  it('always asks "Đăng xuất?", with no second line, and starts on Huỷ', async () => {
    await openAccount();
    const dialog = await askSignOut();
    expect(dialog).toHaveTextContent(/^Đăng xuất\?HuỷĐăng xuất$/);
    expect(within(dialog).getByRole('button', { name: 'Huỷ' })).toHaveFocus();
    await userEvent.click(within(dialog).getByRole('button', { name: 'Huỷ' }));
    expect(screen.queryByRole('alertdialog')).toBeNull();
    expect(called('identity_logout')).toHaveLength(0);
    expect(called('close_editor_for_sign_out')).toHaveLength(0);
  });

  it('Esc on the question only closes the question', async () => {
    await openAccount();
    await askSignOut();
    await userEvent.keyboard('{Escape}');
    expect(screen.queryByRole('alertdialog')).toBeNull();
    expect(screen.getByRole('heading', { level: 1, name: 'Tài khoản' })).toBeInTheDocument();
  });

  it('without a programming window: signs out, goes home, says nothing', async () => {
    await openAccount();
    await userEvent.click(within(await askSignOut()).getByRole('button', { name: 'Đăng xuất' }));
    await waitFor(() => expect(called('identity_logout')).toHaveLength(1));
    // The shell is asked all the same: the screen's idea of the window may be behind (F50).
    expect(called('close_editor_for_sign_out')).toHaveLength(1);
    await act(async () => emit('identity://changed', { state: 'guest', remembered: false }));
    expect(screen.queryByText('Cô Lan')).toBeNull();
    expect(screen.getByLabelText('Email hoặc mã học sinh')).toHaveValue('');
    expect(screen.queryByText(/Đã đăng xuất/)).toBeNull();
  });

  it('with a programming window: closes it through its own save question first', async () => {
    handlers.set('close_editor_for_sign_out', () => true);
    await openAccount({}, true);
    await userEvent.click(within(await askSignOut()).getByRole('button', { name: 'Đăng xuất' }));
    await waitFor(() => expect(called('identity_logout')).toHaveLength(1));
    expect(called('close_editor_for_sign_out')).toHaveLength(1);
  });

  it('staying at the save question keeps the person signed in', async () => {
    handlers.set('close_editor_for_sign_out', () => false);
    await openAccount({}, true);
    await userEvent.click(within(await askSignOut()).getByRole('button', { name: 'Đăng xuất' }));
    await waitFor(() => expect(screen.queryByRole('alertdialog')).toBeNull());
    expect(called('identity_logout')).toHaveLength(0);
    expect(screen.getByRole('heading', { level: 1, name: 'Tài khoản' })).toBeInTheDocument();
  });
});

describe('vocabulary', () => {
  it('the sign-in steps never say "xác minh", "kích hoạt" or "đồng bộ", and "Rogo" only names the sender', async () => {
    handlers.set('identity_login', () => ({ next: 'need_code', email: 'co.lan@example.com' }));
    render(<App />);
    await shellAnswered();
    const seen: string[] = [];
    const grab = () => seen.push(document.body.textContent ?? '');
    grab();
    await userEvent.type(screen.getByLabelText('Email hoặc mã học sinh'), 'co.lan@example.com');
    await userEvent.type(screen.getByLabelText('Mật khẩu'), 'x');
    await userEvent.click(screen.getByRole('button', { name: 'Đăng nhập' }));
    await screen.findByRole('heading', { name: 'Nhập mã trong email' });
    grab();
    await userEvent.click(screen.getByRole('button', { name: 'Quay lại' }));
    await userEvent.click(screen.getByRole('button', { name: 'Quên mật khẩu?' }));
    grab();
    await userEvent.click(screen.getByRole('button', { name: 'Gửi mã' }));
    await screen.findByRole('heading', { name: 'Mật khẩu mới' });
    grab();
    const text = seen.join(' ');
    expect(text).not.toMatch(/xác minh|kích hoạt|đồng bộ|tài khoản Rogo/i);
    const rogo = text.match(/.{0,20}Rogo.{0,30}/g) ?? [];
    for (const part of rogo) expect(part).toMatch(/Rogo Solutions|"Rogo"|rogo\.com\.vn/);
  });
});

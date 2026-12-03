import { act, render, screen, waitFor } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import { describe, expect, it } from 'vitest';

import { App } from '../App';
import { called, emit, handlers, listenMock } from '../test/tauriMock';

const signedIn = (extra: object = {}) => ({
  state: 'signed_in',
  sub: 'tu_1',
  kind: 'adult',
  displayName: 'Cô Lan',
  remembered: false,
  ...extra,
});

describe('account corner of the home screen', () => {
  it('guest: "Khách" and one button, nothing else', async () => {
    render(<App />);
    const group = screen.getByRole('group', { name: 'Tài khoản' });
    expect(group).toHaveTextContent('Khách');
    expect(screen.getAllByRole('button', { name: 'Đăng nhập' })).toHaveLength(1);
    expect(group.querySelectorAll('button')).toHaveLength(1);
  });

  it('signed in: initial and name, menu with the name and Đăng xuất, and the shared-computer line', async () => {
    handlers.set('identity_state', () => signedIn());
    render(<App />);
    const button = await screen.findByRole('button', { name: /Cô Lan/ });
    expect(button).toHaveTextContent('C');
    await userEvent.click(button);
    expect(screen.getByRole('menuitem', { name: 'Đăng xuất' })).toBeInTheDocument();
    expect(screen.getByText('Đóng ThingBlock là đăng xuất.')).toBeInTheDocument();
  });

  it('remembered: no shared-computer line', async () => {
    handlers.set('identity_state', () => signedIn({ remembered: true }));
    render(<App />);
    await userEvent.click(await screen.findByRole('button', { name: /Cô Lan/ }));
    expect(screen.queryByText('Đóng ThingBlock là đăng xuất.')).toBeNull();
  });

  it('offline: the name stays with "· Ngoại tuyến" and a tooltip, no sign-out of the person', async () => {
    handlers.set('identity_state', () => signedIn({ state: 'offline' }));
    render(<App />);
    const button = await screen.findByRole('button', { name: /Ngoại tuyến/ });
    expect(button).toHaveTextContent('Cô Lan · Ngoại tuyến');
    expect(button).toHaveAttribute('title', 'Chưa có mạng. ThingBlock vẫn dùng được.');
  });

  it('follows changes the shell reports', async () => {
    render(<App />);
    await waitFor(() => expect(listenMock).toHaveBeenCalledWith('identity://changed', expect.any(Function)));
    expect(screen.getByText('Khách')).toBeInTheDocument();
    await act(async () => emit('identity://changed', signedIn({ displayName: 'Em Bi', kind: 'student' })));
    expect(screen.getByRole('button', { name: /Em Bi/ })).toBeInTheDocument();
    await act(async () => emit('identity://changed', { state: 'guest', remembered: false }));
    expect(screen.getByText('Khách')).toBeInTheDocument();
  });
});

describe('session ran out', () => {
  it('shows the strip, reopens sign-in from it, and the × hides it', async () => {
    handlers.set('identity_state', () => ({ state: 'expired', remembered: false }));
    render(<App />);
    expect(await screen.findByText('Phiên đăng nhập đã hết. Dự án của bạn vẫn an toàn.')).toBeInTheDocument();
    await userEvent.click(screen.getByRole('button', { name: 'Đăng nhập lại' }));
    expect(screen.getByRole('dialog', { name: 'Đăng nhập' })).toBeInTheDocument();
    await userEvent.keyboard('{Escape}');
    await userEvent.click(screen.getByRole('button', { name: 'Đóng' }));
    expect(screen.queryByText(/Phiên đăng nhập đã hết/)).toBeNull();
  });

  it('never blocks the home screen: the tiles still work', async () => {
    handlers.set('identity_state', () => ({ state: 'expired', remembered: false }));
    render(<App />);
    await screen.findByText(/Phiên đăng nhập đã hết/);
    await userEvent.click(screen.getByRole('button', { name: 'Lập trình tự do' }));
    expect(called('open_editor')).toHaveLength(1);
  });

  it('a disabled account says so and has no "Đăng nhập lại"', async () => {
    handlers.set('identity_state', () => ({ state: 'expired', remembered: false, reason: 'disabled' }));
    render(<App />);
    expect(
      await screen.findByText('Tài khoản này đang bị khoá. Liên hệ email hỗ trợ ThingEdu hoặc quản trị trung tâm của bạn.'),
    ).toBeInTheDocument();
    expect(screen.queryByRole('button', { name: 'Đăng nhập lại' })).toBeNull();
  });

  it('the strip comes back the next time the session runs out', async () => {
    handlers.set('identity_state', () => ({ state: 'expired', remembered: false }));
    render(<App />);
    await userEvent.click(await screen.findByRole('button', { name: 'Đóng' }));
    await act(async () => emit('identity://changed', signedIn()));
    await act(async () => emit('identity://changed', { state: 'expired', remembered: false }));
    expect(screen.getByText(/Phiên đăng nhập đã hết/)).toBeInTheDocument();
  });
});

describe('B5 sign out', () => {
  async function signedInScreen(editorOpen: boolean) {
    handlers.set('identity_state', () => signedIn());
    handlers.set('editor_is_open', () => editorOpen);
    render(<App />);
    await userEvent.click(await screen.findByRole('button', { name: /Cô Lan/ }));
    await waitFor(() => expect(called('editor_is_open')).toHaveLength(1));
  }

  it('without a programming window: signs out at once and says so', async () => {
    await signedInScreen(false);
    await userEvent.click(screen.getByRole('menuitem', { name: 'Đăng xuất' }));
    expect(called('identity_logout')).toHaveLength(1);
    expect(called('close_editor_for_sign_out')).toHaveLength(0);
    expect(await screen.findByText('Đã đăng xuất.')).toBeInTheDocument();
  });

  it('with a programming window: asks first, then closes it through its own save question, then signs out', async () => {
    handlers.set('close_editor_for_sign_out', () => true);
    await signedInScreen(true);
    await userEvent.click(screen.getByRole('menuitem', { name: 'Đăng xuất' }));
    expect(screen.getByRole('dialog', { name: 'Đăng xuất?' })).toHaveTextContent(
      'Cửa sổ lập trình sẽ đóng. Bạn sẽ được hỏi có lưu dự án không.',
    );
    expect(called('identity_logout')).toHaveLength(0);
    await userEvent.click(screen.getByRole('button', { name: 'Đăng xuất' }));
    await waitFor(() => expect(called('identity_logout')).toHaveLength(1));
    expect(called('close_editor_for_sign_out')).toHaveLength(1);
  });

  it('cancelling at the save question keeps the person signed in', async () => {
    handlers.set('close_editor_for_sign_out', () => false);
    await signedInScreen(true);
    await userEvent.click(screen.getByRole('menuitem', { name: 'Đăng xuất' }));
    await userEvent.click(screen.getByRole('button', { name: 'Đăng xuất' }));
    await waitFor(() => expect(called('close_editor_for_sign_out')).toHaveLength(1));
    expect(called('identity_logout')).toHaveLength(0);
    expect(screen.queryByRole('dialog')).toBeNull();
    expect(screen.getByRole('button', { name: /Cô Lan/ })).toBeInTheDocument();
  });

  it('"Huỷ" in the confirmation does nothing', async () => {
    await signedInScreen(true);
    await userEvent.click(screen.getByRole('menuitem', { name: 'Đăng xuất' }));
    await userEvent.click(screen.getByRole('button', { name: 'Huỷ' }));
    expect(called('close_editor_for_sign_out')).toHaveLength(0);
    expect(called('identity_logout')).toHaveLength(0);
  });

  it('after signing out the previous name is gone and the next person starts with an empty box', async () => {
    handlers.set('identity_login', () => ({ next: 'signed_in' }));
    await signedInScreen(false);
    await userEvent.click(screen.getByRole('menuitem', { name: 'Đăng xuất' }));
    await act(async () => emit('identity://changed', { state: 'guest', remembered: false }));
    expect(screen.queryByText('Cô Lan')).toBeNull();
    await userEvent.click(screen.getByRole('button', { name: 'Đăng nhập' }));
    expect(screen.getByLabelText('Email hoặc tên đăng nhập')).toHaveValue('');
  });
});

describe('vocabulary', () => {
  it('the sign-in screens never say "xác minh", "kích hoạt" or "đồng bộ", and "Rogo" only names the sender', async () => {
    handlers.set('identity_login', () => ({ next: 'need_code', email: 'co.lan@example.com' }));
    render(<App />);
    const seen: string[] = [];
    const grab = () => seen.push(document.body.textContent ?? '');
    await userEvent.click(screen.getByRole('button', { name: 'Đăng nhập' }));
    grab();
    await userEvent.type(screen.getByLabelText('Email hoặc tên đăng nhập'), 'co.lan@example.com');
    await userEvent.type(screen.getByLabelText('Mật khẩu'), 'x');
    await userEvent.click(screen.getByRole('button', { name: 'Đăng nhập' }));
    await screen.findByRole('dialog', { name: 'Nhập mã trong email' });
    grab();
    await userEvent.click(screen.getByRole('button', { name: 'Quay lại' }));
    await userEvent.click(screen.getAllByRole('button', { name: 'Quên mật khẩu?' })[0]);
    grab();
    await userEvent.click(screen.getByRole('button', { name: 'Gửi mã' }));
    await screen.findByRole('dialog', { name: 'Đặt mật khẩu mới' });
    grab();
    const text = seen.join(' ');
    expect(text).not.toMatch(/xác minh|kích hoạt|đồng bộ|tài khoản Rogo/i);
    const rogo = text.match(/.{0,20}Rogo.{0,30}/g) ?? [];
    for (const part of rogo) expect(part).toMatch(/Rogo Solutions|"Rogo"/);
  });
});

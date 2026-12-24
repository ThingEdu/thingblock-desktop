import { act, render, screen, waitFor, within } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import { afterEach, describe, expect, it, vi } from 'vitest';

import { App } from './App';
import { setLang } from './i18n';
import { called, emit, handlers, shellAnswered } from './test/tauriMock';

const adult = { state: 'signed_in', kind: 'adult', displayName: 'Cô Lan', remembered: true };
const release = { devices: true, notebook: true, pair: 'release' };

const main = () => within(screen.getByRole('main'));
const side = () => within(screen.getByRole('complementary'));
/** A product card of the home screen (the sidebar has the same names). */
const card = (name: string) => main().getByRole('button', { name: new RegExp(`^${name}`) });

async function signedIn(extra: object = {}, caps: object = release) {
  handlers.set('identity_state', () => ({ ...adult, ...extra }));
  handlers.set('shell_capabilities', () => caps);
  render(<App />);
  await shellAnswered();
  await screen.findByRole('complementary');
  await waitFor(() => expect(called('shell_capabilities')).toHaveLength(1));
}

function network(online: boolean) {
  vi.spyOn(window.navigator, 'onLine', 'get').mockReturnValue(online);
}

afterEach(() => {
  vi.restoreAllMocks();
  setLang('vi');
});

describe('while the kept session is looked for (F44)', () => {
  const restoring = { state: 'guest', remembered: false, restoring: true };

  it('waits, offers no sign-in, and opens home when the session is back', async () => {
    handlers.set('identity_state', () => restoring);
    handlers.set('shell_capabilities', () => release);
    render(<App />);
    await shellAnswered();
    expect(await screen.findByText('Đang kiểm tra phiên đăng nhập…')).toBeInTheDocument();
    expect(screen.queryByLabelText('Mật khẩu')).toBeNull();
    expect(screen.queryByRole('button', { name: 'Đăng nhập' })).toBeNull();
    await act(async () => emit('identity://changed', { ...adult, restoring: false }));
    expect(await screen.findByRole('complementary')).toBeInTheDocument();
    expect(screen.queryByText('Đang kiểm tra phiên đăng nhập…')).toBeNull();
  });

  it('F58: offers no sign-in box before the shell has answered at all', () => {
    handlers.set('identity_state', () => new Promise(() => undefined));
    render(<App />);
    expect(screen.getByText('Đang kiểm tra phiên đăng nhập…')).toBeInTheDocument();
    expect(screen.queryByLabelText('Mật khẩu')).toBeNull();
  });

  it('offers the sign-in once it is known there is no session, also if the event was missed', async () => {
    let answer: object = restoring;
    handlers.set('identity_state', () => answer);
    render(<App />);
    await shellAnswered();
    expect(await screen.findByText('Đang kiểm tra phiên đăng nhập…')).toBeInTheDocument();
    answer = { state: 'guest', remembered: false, restoring: false };
    expect(await screen.findByLabelText('Mật khẩu', {}, { timeout: 2500 })).toBeInTheDocument();
  });
});

describe('front page, signed out (AC3)', () => {
  it('introduces the three products and the devices, with nothing of them to press', async () => {
    handlers.set('shell_capabilities', () => release);
    render(<App />);
    await shellAnswered();
    expect(await screen.findByText('Thiết bị thông minh')).toBeInTheDocument();
    expect(screen.getByText('Giáo dục STEM')).toBeInTheDocument();
    expect(screen.getByRole('heading', { name: 'Học bằng cách làm.' })).toBeInTheDocument();
    for (const text of ['ThingBlock', 'Thing Notebook', 'Thing Remote', 'Lập trình kéo thả cho robot.']) {
      expect(screen.getByText(text).closest('button')).toBeNull();
    }
    expect(screen.getByText('Thiết bị thông minh').closest('button')).toBeNull();
    // Only the language, the sign-in steps and the account web page can be pressed.
    expect(screen.getAllByRole('button').map((b) => b.textContent)).toEqual([
      'Tiếng Việt',
      'Hiện',
      'Quên mật khẩu?',
      'Đăng nhập',
      'Tạo tài khoản',
    ]);
    expect(screen.getByRole('heading', { level: 1, name: 'Đăng nhập' })).toBeInTheDocument();
    expect(screen.queryByRole('complementary')).toBeNull();
  });

  it('keeps the devices strip while the device service of the build is not running', async () => {
    handlers.set('shell_capabilities', () => ({ ...release, devices: false, devicesBundled: true }));
    render(<App />);
    await shellAnswered();
    expect(await screen.findByText('Thiết bị thông minh')).toBeInTheDocument();
  });

  it('says there is no network and locks the sign-in when the service cannot be reached', async () => {
    handlers.set('shell_capabilities', () => release);
    handlers.set('identity_server_reachable', () => false);
    render(<App />);
    await shellAnswered();
    expect(await screen.findByText('Chưa có mạng')).toBeInTheDocument();
    expect(screen.getByRole('button', { name: 'Đăng nhập' })).toBeDisabled();
    expect(screen.getByText('Thiết bị thông minh')).toBeInTheDocument();
  });

  it('does not introduce devices in a build without the device service', async () => {
    render(<App />);
    await shellAnswered();
    await screen.findByText('Thing Remote');
    await waitFor(() => expect(called('shell_capabilities')).toHaveLength(1));
    expect(screen.queryByText('Thiết bị thông minh')).toBeNull();
  });

  it('without a network the first sign-in waits: pill, line, locked button', async () => {
    network(false);
    render(<App />);
    await shellAnswered();
    expect(screen.getByText('Chưa có mạng')).toBeInTheDocument();
    expect(screen.getByText('Chưa có mạng. Lần đăng nhập đầu cần có mạng.')).toBeInTheDocument();
    const submit = screen.getByRole('button', { name: 'Đăng nhập' });
    expect(submit).toBeDisabled();
    await userEvent.type(screen.getByLabelText('Mật khẩu'), 'x{Enter}');
    expect(called('identity_login')).toHaveLength(0);

    network(true);
    await act(async () => void window.dispatchEvent(new Event('online')));
    expect(submit).toBeEnabled();
    expect(screen.queryByText('Chưa có mạng')).toBeNull();
  });

  it('follows the language picked in the system menu, and ignores anything else', async () => {
    render(<App />);
    await shellAnswered();
    await act(async () => emit('shell://language', 'en'));
    expect(screen.getByLabelText('Email or student ID')).toBeInTheDocument();
    expect(screen.getByRole('heading', { name: 'Learn by making.' })).toBeInTheDocument();
    await act(async () => emit('shell://language', 'fr'));
    expect(screen.getByLabelText('Email or student ID')).toBeInTheDocument();
    await act(async () => emit('shell://language', 'vi'));
    expect(screen.getByLabelText('Email hoặc mã học sinh')).toBeInTheDocument();
  });
});

describe('nothing opens without a sign-in (AC14)', () => {
  it('a guest has no way to the programming window or to Thing Notebook', async () => {
    render(<App />);
    await shellAnswered();
    await screen.findByText('ThingBlock');
    await userEvent.click(screen.getByText('ThingBlock'));
    await userEvent.click(screen.getByText('Thing Notebook'));
    expect(called('open_editor')).toHaveLength(0);
    expect(called('notebook_open')).toHaveLength(0);
    expect(screen.queryByRole('button', { name: /ThingBlock/ })).toBeNull();
  });
});

describe('the frame after sign-in (AC5)', () => {
  it('has the account card, Trang chủ, the two groups and the clock', async () => {
    vi.useFakeTimers({ toFake: ['Date'] });
    vi.setSystemTime(new Date(2026, 11, 24, 9, 41));
    await signedIn();
    expect(side().getByRole('button', { name: 'Tài khoản' })).toHaveTextContent('Cô Lan');
    expect(side().getByRole('button', { name: 'Trang chủ' })).toHaveAttribute('aria-current', 'page');
    const products = within(side().getByRole('navigation', { name: 'Sản phẩm' }));
    expect(products.getAllByRole('button').map((b) => b.textContent)).toEqual([
      'ThingBlock',
      'Thing Notebook',
      'Thing Remote',
    ]);
    // F84: the group of the sidebar carries the screen's name; the home strip names itself.
    const devices = within(side().getByRole('navigation', { name: 'Thiết bị thông minh' }));
    expect(devices.getByRole('button', { name: 'Thiết bị thông minh' })).toBeEnabled();
    const bar = within(screen.getByRole('banner'));
    expect(bar.getByText('09:41')).toBeInTheDocument();
    expect(bar.getByText('Thứ Năm')).toBeInTheDocument();
    expect(bar.getByText('24/12/2026')).toBeInTheDocument();
    await act(async () => emit('shell://language', 'en'));
    expect(bar.getByText('Thursday')).toBeInTheDocument();
  });

  it('a sign-in lands on the home screen', async () => {
    render(<App />);
    await shellAnswered();
    await waitFor(() => expect(called('identity_state')).toHaveLength(1));
    await act(async () => emit('identity://changed', adult));
    expect(main().getByRole('heading', { name: 'Sản phẩm' })).toBeInTheDocument();
    expect(called('notebook_open')).toHaveLength(0);
  });

  it('Thing Remote leads to the robot picker, with a way out', async () => {
    await signedIn();
    await userEvent.click(card('Thing Remote'));
    expect(screen.getByRole('heading', { level: 1, name: 'Thing Remote' })).toBeInTheDocument();
    expect(screen.getByRole('heading', { name: 'Chọn robot để lái' })).toBeInTheDocument();
    await userEvent.click(side().getByRole('button', { name: 'Trang chủ' }));
    await userEvent.click(side().getByRole('button', { name: 'Thing Remote' }));
    await userEvent.keyboard('{Escape}');
    expect(card('ThingBlock')).toBeInTheDocument();
  });
});

describe('home screen (AC6)', () => {
  it('three products and the devices apart; a count only once the list was read', async () => {
    let answer: (list: unknown) => void = () => undefined;
    handlers.set('devices_state', () => ({ state: 'ready', signedIn: true, thingeduState: 'active' }));
    handlers.set('devices_list', () => new Promise((resolve) => (answer = resolve)));
    await signedIn();
    expect(main().getByRole('button', { name: /^Thiết bị thông minh/ })).toHaveTextContent(/^Thiết bị thông minh$/);
    // The strip names itself: no section title saying the same above it.
    expect(main().queryByRole('heading', { name: 'Thiết bị thông minh' })).toBeNull();
    await waitFor(() => expect(called('devices_list')).toHaveLength(1));
    await act(async () =>
      answer({ devices: [{ id: '1', power: 'on' }, { id: '2', power: 'off' }] }),
    );
    expect(main().getByText('2 thiết bị · 1 đang bật')).toBeInTheDocument();
  });

  it('says so when the programming window cannot be opened', async () => {
    handlers.set('open_editor', () => {
      throw new Error('boom');
    });
    await signedIn();
    await userEvent.click(card('ThingBlock'));
    expect(await screen.findByText(/Không mở được cửa sổ lập trình/)).toBeInTheDocument();
  });

  it('opens ThingBlock from the card and from the sidebar', async () => {
    await signedIn();
    await userEvent.click(card('ThingBlock'));
    await userEvent.click(side().getByRole('button', { name: 'ThingBlock' }));
    expect(called('open_editor')).toHaveLength(2);
  });

  it('opens Thing Notebook once and says so', async () => {
    handlers.set('notebook_open', () => ({ opened: 'handoff' }));
    await signedIn();
    await userEvent.click(card('Thing Notebook'));
    expect(called('notebook_open')).toHaveLength(1);
    expect(await screen.findByText('Đã mở Thing Notebook trong trình duyệt.')).toBeInTheDocument();
  });

  it('keeps the Notebook error sentences', async () => {
    handlers.set('notebook_open', () => ({ opened: 'none', notice: 'browser' }));
    await signedIn();
    await userEvent.click(card('Thing Notebook'));
    expect(await screen.findByText('Không mở được trình duyệt.')).toBeInTheDocument();
  });

  it('has no Thing Notebook, card or item, when the build has no server pair', async () => {
    await signedIn({}, { devices: false, notebook: false, pair: null });
    expect(screen.queryByText('Thing Notebook')).toBeNull();
    expect(screen.getAllByText('Thing Remote')).toHaveLength(2);
  });
});

describe('student (AC7)', () => {
  it('has the three products and no devices group or strip', async () => {
    await signedIn({ kind: 'student' });
    for (const name of ['ThingBlock', 'Thing Notebook', 'Thing Remote']) expect(card(name)).toBeEnabled();
    expect(screen.queryByRole('navigation', { name: 'Thiết bị thông minh' })).toBeNull();
    expect(screen.queryByText('Thiết bị thông minh')).toBeNull();
    expect(called('devices_list')).toHaveLength(0);
  });
});

describe('no network, session ended (AC8)', () => {
  it('a kept session without a network: ThingBlock and Thing Remote work, the rest is off', async () => {
    await signedIn({ state: 'offline' });
    expect(screen.getByText('Chưa có mạng')).toBeInTheDocument();
    expect(card('Thing Notebook')).toBeDisabled();
    expect(side().getByRole('button', { name: 'Thing Notebook' })).toBeDisabled();
    expect(card('Thiết bị thông minh')).toBeDisabled();
    expect(side().getByRole('button', { name: 'Thiết bị thông minh' })).toBeDisabled();
    await userEvent.click(card('ThingBlock'));
    expect(called('open_editor')).toHaveLength(1);
    await userEvent.click(card('Thing Remote'));
    expect(screen.getByRole('heading', { level: 1, name: 'Thing Remote' })).toBeInTheDocument();
  });

  it('session ran out: back to the front page with the email filled in and a short line', async () => {
    await signedIn();
    await userEvent.click(side().getByRole('button', { name: 'Tài khoản' }));
    await act(async () =>
      emit('identity://changed', { state: 'expired', remembered: false, email: 'co.lan@example.com' }),
    );
    expect(screen.getByLabelText('Email hoặc mã học sinh')).toHaveValue('co.lan@example.com');
    expect(screen.getByLabelText('Mật khẩu')).toHaveFocus();
    expect(screen.getByText('Hết phiên đăng nhập.')).toBeInTheDocument();
    expect(screen.queryByRole('complementary')).toBeNull();
  });

  it('session ran out at start-up, with no email: an empty box', async () => {
    handlers.set('identity_state', () => ({ state: 'expired', remembered: false }));
    render(<App />);
    await shellAnswered();
    expect(await screen.findByText('Hết phiên đăng nhập.')).toBeInTheDocument();
    expect(screen.getByLabelText('Email hoặc mã học sinh')).toHaveValue('');
  });

  it('the sentence stays on the sign-in column, it is not a passing note (F46)', async () => {
    vi.useFakeTimers({ shouldAdvanceTime: true });
    try {
      handlers.set('identity_state', () => ({ state: 'expired', remembered: false }));
      render(<App />);
      await shellAnswered();
      expect(await screen.findByText('Hết phiên đăng nhập.')).toBeInTheDocument();
      await act(() => vi.advanceTimersByTimeAsync(60_000));
      expect(screen.getAllByText('Hết phiên đăng nhập.')).toHaveLength(1);
      expect(screen.queryByRole('button', { name: 'Về cửa sổ ThingBlock' })).toBeNull();
    } finally {
      vi.useRealTimers();
    }
  });

  it('with the programming window open: a way back to the work, before and after signing in', async () => {
    handlers.set('editor_is_open', () => true);
    await signedIn();
    expect(screen.queryByRole('button', { name: 'Về cửa sổ ThingBlock' })).toBeNull();
    await act(async () => emit('identity://changed', { state: 'expired', remembered: false }));
    expect(screen.getByText('Cửa sổ ThingBlock vẫn đang mở. Quay lại để lưu bài.')).toBeInTheDocument();
    await userEvent.click(screen.getByRole('button', { name: 'Về cửa sổ ThingBlock' }));
    expect(called('open_editor')).toHaveLength(1);

    await act(async () => emit('identity://changed', adult));
    await userEvent.click(screen.getByRole('button', { name: 'Về cửa sổ ThingBlock' }));
    expect(called('open_editor')).toHaveLength(2);
    await act(async () => emit('shell://editor-open', false));
    expect(screen.queryByRole('button', { name: 'Về cửa sổ ThingBlock' })).toBeNull();
  });

  it('a disabled account keeps its sentence, on the sign-in column', async () => {
    handlers.set('identity_state', () => ({ state: 'expired', remembered: false, reason: 'disabled' }));
    render(<App />);
    await shellAnswered();
    expect(
      await screen.findByText('Tài khoản này đang bị khoá. Liên hệ email hỗ trợ ThingEdu hoặc quản trị trung tâm của bạn.'),
    ).toBeInTheDocument();
    expect(screen.queryByText('Hết phiên đăng nhập.')).toBeNull();
  });
});

import { act, render, screen, waitFor, within } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import { afterEach, describe, expect, it, vi } from 'vitest';

import { App } from '../App';
import { setLang } from '../i18n';
import { called, emit, handlers, shellAnswered } from '../test/tauriMock';
import { LIST_WAIT_MS } from './useProjects';
import { when } from './when';

const adult = { state: 'signed_in', sub: 'tu_a', kind: 'adult', displayName: 'Cô Lan', remembered: true };
const caps = { devices: true, notebook: true, pair: 'release' };
const row = (n: number, title: string) => ({
  id: `0000000${n}-0000-4000-8000-000000000000`,
  title,
  rev: 1,
  sizeBytes: 10,
  updatedAt: `2026-11-0${n}T10:00:00Z`,
});
const rows = [row(4, 'Đèn báo hiệu'), row(3, 'Xe dò line'), row(2, 'Đèn giao thông'), row(1, 'Robot tránh vật cản')];
const refuse = (code: string) => () => Promise.reject({ code });

async function home(list: () => unknown = () => ({ projects: rows, canSave: true }), identity: object = adult) {
  handlers.set('identity_state', () => identity);
  handlers.set('shell_capabilities', () => caps);
  handlers.set('projects_list', list);
  const view = render(<App />);
  await shellAnswered();
  await screen.findByRole('complementary');
  return view;
}

const side = () => within(screen.getByRole('complementary'));
const main = () => within(screen.getByRole('main'));
const openList = async () => userEvent.click(await side().findByRole('button', { name: 'Bài của tôi' }));
const act_ = async (title: string, action: string) => {
  await userEvent.click(await screen.findByRole('button', { name: `Thao tác với ${title}` }));
  await userEvent.click(screen.getByRole('menuitem', { name: action }));
};

afterEach(() => setLang('vi'));

describe('the home screen', () => {
  it('shows the three newest projects and the way to all of them', async () => {
    await home();
    const strip = within(await screen.findByRole('region', { name: 'Bài gần đây' }));
    expect(strip.getAllByRole('button').map((b) => b.textContent)).toEqual([
      'Đèn báo hiệu',
      'Xe dò line',
      'Đèn giao thông',
      'Tất cả',
    ]);
    await userEvent.click(strip.getByRole('button', { name: 'Xe dò line' }));
    expect(called('projects_open')[0].args).toEqual({ id: rows[1].id, title: 'Xe dò line' });
    await userEvent.click(strip.getByRole('button', { name: 'Tất cả' }));
    expect(screen.getByRole('heading', { level: 1, name: 'Bài của tôi' })).toBeInTheDocument();
  });

  it('shows nothing of them on a server without saved projects', async () => {
    await home(refuse('off'));
    await waitFor(() => expect(called('projects_list').length).toBeGreaterThan(0));
    await shellAnswered();
    expect(screen.queryByText('Bài gần đây')).toBeNull();
    expect(screen.queryByText('Bài của tôi')).toBeNull();
  });

  it('has no empty strip when nothing is saved, and keeps the entry', async () => {
    await home(() => ({ projects: [], canSave: true }));
    expect(await side().findByRole('button', { name: 'Bài của tôi' })).toBeInTheDocument();
    expect(screen.queryByText('Bài gần đây')).toBeNull();
  });

  it('without a network says so and asks for nothing', async () => {
    await home(undefined, { ...adult, state: 'offline' });
    expect(await screen.findByText('Chưa có mạng. Mở tệp trên máy bằng ThingBlock.')).toBeInTheDocument();
    expect(called('projects_list')).toHaveLength(0);
    await openList();
    expect(screen.getByRole('heading', { name: 'Chưa có mạng' })).toBeInTheDocument();
  });

  it('reads the list again when it comes back to the front', async () => {
    await home();
    await screen.findByRole('region', { name: 'Bài gần đây' });
    const before = called('projects_list').length;
    await act(async () => emit('shell://home-visible', false));
    await act(async () => emit('shell://home-visible', true));
    await waitFor(() => expect(called('projects_list').length).toBe(before + 1));
  });

  it("never shows one account's projects to the next", async () => {
    let answer = () => ({ projects: rows, canSave: true }) as unknown;
    await home(() => answer());
    await screen.findByRole('region', { name: 'Bài gần đây' });
    answer = () => new Promise(() => undefined);
    await act(async () => emit('identity://changed', { ...adult, sub: 'tu_b' }));
    expect(screen.queryByText('Đèn báo hiệu')).toBeNull();
  });
});

describe('"Bài của tôi"', () => {
  it('lists them and opens one', async () => {
    await home();
    await openList();
    expect(screen.getByText('Bài ThingBlock trên đám mây, chỉ mình bạn thấy')).toBeInTheDocument();
    expect(await main().findAllByRole('listitem')).toHaveLength(4);
    await userEvent.click(main().getByRole('button', { name: /^Xe dò line/ }));
    expect(called('projects_open')[0].args).toEqual({ id: rows[1].id, title: 'Xe dò line' });
  });

  it('says it is opening while the project is fetched', async () => {
    await home();
    handlers.set('projects_open', () => new Promise(() => undefined));
    await openList();
    await userEvent.click(await main().findByRole('button', { name: /^Xe dò line/ }));
    expect(screen.getByText('Đang mở «Xe dò line»…')).toBeInTheDocument();
  });

  it('can be cancelled while the project is fetched', async () => {
    await home();
    const pending: ((reason: unknown) => void)[] = [];
    handlers.set('projects_open', () => new Promise((_, reject) => pending.push(reject)));
    await openList();
    await userEvent.click(await main().findByRole('button', { name: /^Xe dò line/ }));
    await userEvent.click(main().getByRole('button', { name: 'Huỷ' }));
    expect(called('projects_cancel_open')).toHaveLength(1);
    expect(await main().findAllByRole('listitem')).toHaveLength(4);

    // The first one ends late: it says nothing and leaves the next one on screen.
    await userEvent.click(main().getByRole('button', { name: /^Đèn giao thông/ }));
    await act(async () => pending[0]({ code: 'cancelled' }));
    expect(screen.getByText('Đang mở «Đèn giao thông»…')).toBeInTheDocument();
    expect(screen.queryByText('Chưa mở được bài. Thử lại.')).toBeNull();
  });

  it('renames', async () => {
    await home();
    await openList();
    await act_('Xe dò line', 'Đổi tên');
    const box = within(screen.getByRole('alertdialog'));
    const field = box.getByLabelText('Tên bài');
    await userEvent.clear(field);
    expect(box.getByRole('button', { name: 'Đổi tên' })).toBeDisabled();
    await userEvent.type(field, 'Xe mới{Enter}');
    expect(called('projects_rename')[0].args).toEqual({ id: rows[1].id, title: 'Xe mới' });
    await waitFor(() => expect(screen.queryByRole('alertdialog')).toBeNull());
  });

  it('asks before it deletes', async () => {
    await home();
    await openList();
    await act_('Xe dò line', 'Xoá');
    expect(screen.getByText('Xoá «Xe dò line»?')).toBeInTheDocument();
    expect(screen.getByText('Bài bị xoá khỏi đám mây. Tệp trên máy không đổi.')).toBeInTheDocument();
    await userEvent.click(within(screen.getByRole('alertdialog')).getByRole('button', { name: 'Huỷ' }));
    expect(called('projects_delete')).toHaveLength(0);
    await act_('Xe dò line', 'Xoá');
    await userEvent.click(within(screen.getByRole('alertdialog')).getByRole('button', { name: 'Xoá' }));
    expect(called('projects_delete')[0].args).toEqual({ id: rows[1].id });
  });

  it('saves a copy to the computer', async () => {
    await home();
    handlers.set('projects_download', () => 'saved');
    await openList();
    await act_('Xe dò line', 'Tải về máy');
    expect(await screen.findByText('Đã lưu vào máy.')).toBeInTheDocument();
  });

  it('a project deleted elsewhere is said to be gone', async () => {
    await home();
    handlers.set('projects_download', refuse('PROJECT_NOT_FOUND'));
    await openList();
    await act_('Xe dò line', 'Tải về máy');
    expect(await screen.findByText('Bài đã bị xoá.')).toBeInTheDocument();
  });

  it('has its empty state, also for an account that may not save', async () => {
    await home(() => ({ projects: [], canSave: false }), { ...adult, kind: 'student' });
    await openList();
    expect(await screen.findByRole('heading', { name: 'Chưa có bài nào' })).toBeInTheDocument();
    expect(screen.getByText('Lưu đám mây chưa dùng được với tài khoản này.')).toBeInTheDocument();
    await userEvent.click(main().getByRole('button', { name: 'Mở ThingBlock' }));
    expect(called('open_editor')).toHaveLength(1);
  });

  it('says when the list cannot be loaded and tries again', async () => {
    let fail = false;
    await home(() => (fail ? Promise.reject({ code: 'UNAVAILABLE' }) : { projects: [], canSave: true }));
    await side().findByRole('button', { name: 'Bài của tôi' });
    fail = true;
    await openList();
    expect(await screen.findByRole('alert')).toHaveTextContent('Chưa tải được danh sách');
    fail = false;
    await userEvent.click(main().getByRole('button', { name: 'Thử lại' }));
    expect(await screen.findByRole('heading', { name: 'Chưa có bài nào' })).toBeInTheDocument();
  });

  it('offers a new project only while no programming window is open', async () => {
    await home();
    await openList();
    await userEvent.click(screen.getByRole('button', { name: 'Bài mới' }));
    expect(called('open_editor')).toHaveLength(1);
    await act(async () => emit('shell://editor-open', true));
    expect(screen.queryByRole('button', { name: 'Bài mới' })).toBeNull();
  });
});

describe('what the programming window asks for', () => {
  it('opens the devices or the projects', async () => {
    handlers.set('devices_state', () => ({ state: 'ready', signedIn: true, thingeduState: 'active' }));
    handlers.set('devices_list', () => ({ devices: [] }));
    await home();
    await act(async () => emit('shell://home-target', 'devices'));
    expect(screen.getByRole('heading', { level: 1, name: 'Thiết bị thông minh' })).toBeInTheDocument();
    await act(async () => emit('shell://home-target', 'projects'));
    expect(screen.getByRole('heading', { level: 1, name: 'Bài của tôi' })).toBeInTheDocument();
  });

  it('is left alone on a signed-out screen', async () => {
    handlers.set('shell_capabilities', () => caps);
    render(<App />);
    await shellAnswered();
    await act(async () => emit('shell://home-target', 'projects'));
    expect(screen.queryByRole('complementary')).toBeNull();
    expect(screen.getByRole('heading', { level: 1, name: 'Đăng nhập' })).toBeInTheDocument();
  });
});

describe('"Lập trình" on a device card', () => {
  it('is on what can be switched only, and opens ThingBlock with it', async () => {
    handlers.set('devices_state', () => ({ state: 'ready', signedIn: true, thingeduState: 'active' }));
    handlers.set('devices_list', () => ({
      devices: [
        { id: 'at20', name: 'AT20', kind: 'light', power: 'on', capabilities: ['power'] },
        { id: 'one', name: 'Neo One', kind: 'gateway', power: 'unknown', capabilities: [] },
      ],
    }));
    await home();
    await userEvent.click(await side().findByRole('button', { name: 'Thiết bị thông minh' }));
    const link = await screen.findByRole('button', { name: 'Lập trình AT20 bằng ThingBlock' });
    expect(screen.queryByRole('button', { name: 'Lập trình Neo One bằng ThingBlock' })).toBeNull();
    await userEvent.click(link);
    expect(called('devices_program')[0].args).toEqual({ id: 'at20', element: null });
  });
});

describe('when a project was saved', () => {
  const now = new Date(2026, 11, 24, 12, 0);
  it('reads as today, yesterday or a date', () => {
    expect(when(new Date(2026, 11, 24, 9, 35).toISOString(), 'vi', now)).toBe('09:35 hôm nay');
    expect(when(new Date(2026, 11, 23, 9, 35).toISOString(), 'vi', now)).toBe('Hôm qua');
    expect(when(new Date(2026, 11, 20).toISOString(), 'vi', now)).toBe('20/12');
    expect(when('not a date', 'vi', now)).toBe('');
  });
});

// The programming window's "Mở bài của tôi…" sends the person here also when there is no cloud.
describe('the list screen that cannot be filled', () => {
  const openFromEditor = async () => {
    await act(async () => emit('shell://home-target', 'projects'));
    return screen.findByRole('heading', { level: 1, name: 'Bài của tôi' });
  };
  const back = async () => {
    await userEvent.click(main().getByRole('button', { name: 'Quay lại' }));
    expect(screen.getByRole('heading', { name: 'Sản phẩm' })).toBeInTheDocument();
  };

  it('says when there is no cloud saving, instead of loading for ever', async () => {
    await home(refuse('off'));
    await openFromEditor();
    expect(await screen.findByText('Lưu đám mây chưa dùng được với tài khoản này.')).toBeInTheDocument();
    expect(screen.queryByText('Đang tải danh sách…')).toBeNull();
    await back();
  });

  it('gives up on an answer that does not come, and offers another try', async () => {
    vi.useFakeTimers({ shouldAdvanceTime: true });
    try {
      await home(() => new Promise(() => undefined));
      await openFromEditor();
      expect(screen.getByText('Đang tải danh sách…')).toBeInTheDocument();
      await act(() => vi.advanceTimersByTimeAsync(LIST_WAIT_MS));
      expect(screen.getByRole('alert')).toHaveTextContent('Chưa tải được danh sách');
      const asked = called('projects_list').length;
      await userEvent.click(main().getByRole('button', { name: 'Thử lại' }));
      expect(called('projects_list').length).toBe(asked + 1);
      await back();
    } finally {
      vi.useRealTimers();
    }
  });
});

import { render, screen } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import { describe, expect, it, vi } from 'vitest';

import {
  EmptyState,
  ICON_PATHS,
  Icon,
  Row,
  SignInCard,
  SkeletonList,
  StatusDot,
  Tile,
  TopBar,
} from './index';

describe('home tile', () => {
  it('shows a lock with its name instead of the arrow, and still presses', async () => {
    const press = vi.fn();
    render(<Tile icon="hub" name="Thiết bị" lockedLabel="Cần đăng nhập" onPress={press} />);
    const tile = screen.getByRole('button', { name: /Thiết bị/ });
    expect(screen.getByRole('img', { name: 'Cần đăng nhập' })).toBeInTheDocument();
    expect(tile.querySelector('[data-icon="arrow"]')).toBeNull();
    await userEvent.click(tile);
    expect(press).toHaveBeenCalledTimes(1);
  });

  it('cannot be pressed when disabled', async () => {
    const press = vi.fn();
    render(<Tile icon="book" name="Sổ tay" external disabled onPress={press} />);
    await userEvent.click(screen.getByRole('button', { name: 'Sổ tay' }));
    expect(press).not.toHaveBeenCalled();
    expect(document.querySelector('[data-icon="ext"]')).not.toBeNull();
  });
});

describe('rows and states', () => {
  it('a row without onPress has nothing to press', () => {
    render(<Row icon="bulb" title="Đèn bàn" subtitle={<StatusDot tone="ok">Bật</StatusDot>} />);
    expect(screen.queryByRole('button')).toBeNull();
    expect(screen.getByText('Bật')).toBeInTheDocument();
  });

  it('a device whose state is unknown has only its name: no line, no dot', () => {
    render(<Row icon="hub" title="Bộ điều khiển trung tâm" />);
    expect(document.querySelector('.te-row-text')).toHaveTextContent(/^Bộ điều khiển trung tâm$/);
    expect(document.querySelector('.te-row-text small, .te-dot')).toBeNull();
  });

  it('a failed load is announced and can be retried', async () => {
    const retry = vi.fn();
    render(<EmptyState icon="alert" error title="Chưa kết nối được thiết bị" actionLabel="Thử lại" onAction={retry} />);
    expect(screen.getByRole('alert')).toHaveTextContent('Chưa kết nối được thiết bị');
    await userEvent.click(screen.getByRole('button', { name: 'Thử lại' }));
    expect(retry).toHaveBeenCalledTimes(1);
  });

  it('the skeleton has one row per width', () => {
    render(<SkeletonList widths={[62, 38, 44]} />);
    expect(document.querySelectorAll('.te-row')).toHaveLength(3);
  });

  it('the logo is a file of the app, and the card has a back button only when asked', () => {
    render(
      <>
        <TopBar />
        <SignInCard>x</SignInCard>
      </>,
    );
    expect(screen.getByRole('img', { name: 'ThingEdu' }).getAttribute('src')).not.toMatch(/^(data|https?):/);
    expect(screen.queryByRole('button')).toBeNull();
  });

  it('every icon draws its path', () => {
    for (const name of Object.keys(ICON_PATHS) as (keyof typeof ICON_PATHS)[]) {
      const { container, unmount } = render(<Icon name={name} />);
      expect(container.querySelector('path')?.getAttribute('d')).toBe(ICON_PATHS[name]);
      unmount();
    }
  });
});
